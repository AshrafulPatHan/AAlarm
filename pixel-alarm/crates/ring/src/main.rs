//! `pixel-ring` — the only binary that links audio.
//!
//! Started by `pixel-alarmd` when an alarm or timer is due. It loops the chosen
//! tone, shows a compact always-on-top popup with the alarm note, and exits
//! after Snooze or Dismiss.

#![forbid(unsafe_code)]

use std::fs::File;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use eframe::egui;
use pixel_alarm_core::ipc::{self, Request, Response};
use pixel_alarm_core::model::{Config, Theme};
use pixel_alarm_core::storage;
use pixel_alarm_core::worldtime;
use rodio::source::{SineWave, Source};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Silkscreen-Regular.ttf");

fn main() -> Result<()> {
    let args = Args::parse()?;
    let config = load_config();
    let alarm = args
        .alarm_id
        .as_deref()
        .and_then(|id| config.alarm(id))
        .cloned();

    let tone = alarm
        .as_ref()
        .map(|alarm| alarm.tone.clone())
        .unwrap_or_else(|| args.tone.clone());
    let label = alarm
        .as_ref()
        .map(|alarm| alarm.label.clone())
        .unwrap_or_else(|| {
            if args.label.trim().is_empty() {
                "Timer".to_owned()
            } else {
                args.label.clone()
            }
        });
    let note = alarm
        .as_ref()
        .map(|alarm| alarm.note.clone())
        .unwrap_or_default();
    let snooze_minutes = alarm
        .as_ref()
        .map(|alarm| alarm.snooze_minutes_or(config.settings.snooze_minutes))
        .unwrap_or(args.snooze_minutes.clamp(1, 180));

    let (audio, audio_error) = match Audio::start(&config, &tone) {
        Ok(audio) => (Some(audio), None),
        Err(error) => (None, Some(error.to_string())),
    };

    let app = RingApp {
        label,
        note,
        alarm_id: args.alarm_id,
        is_timer: args.timer,
        snooze_minutes,
        audio,
        audio_error,
        snooze_error: None,
        theme: config.settings.theme,
        use_24h: config.settings.use_24h,
        show_seconds: config.settings.show_seconds,
        focused: false,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([430.0, 340.0])
            .with_min_inner_size([320.0, 230.0])
            .with_always_on_top()
            .with_resizable(true),
        ..Default::default()
    };

    eframe::run_native(
        "pixel-alarm · ringing",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow!("could not open the ring window: {error}"))
}

#[derive(Debug, Default)]
struct Args {
    alarm_id: Option<String>,
    snooze_minutes: u32,
    timer: bool,
    tone: String,
    label: String,
}

impl Args {
    fn parse() -> Result<Self> {
        let mut parsed = Self {
            snooze_minutes: 5,
            tone: "beep".to_owned(),
            label: "Timer".to_owned(),
            ..Self::default()
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--alarm" => {
                    parsed.alarm_id = Some(args.next().context("--alarm needs an id")?);
                }
                "--snooze" => {
                    parsed.snooze_minutes = args
                        .next()
                        .context("--snooze needs minutes")?
                        .parse::<u32>()
                        .context("invalid --snooze value")?
                        .clamp(1, 180);
                }
                "--timer" => parsed.timer = true,
                "--tone" => {
                    parsed.tone = args.next().context("--tone needs a name")?;
                }
                "--label" => {
                    parsed.label = args.next().context("--label needs text")?;
                }
                "--help" | "-h" => {
                    println!(
                        "pixel-ring [--alarm ID] [--snooze MINUTES] [--timer] [--tone NAME] [--label TEXT]"
                    );
                    std::process::exit(0);
                }
                other => bail!("unknown argument {other:?}"),
            }
        }
        Ok(parsed)
    }
}

fn load_config() -> Config {
    let Ok(path) = storage::config_path() else {
        return Config::default();
    };
    match storage::load_config(&path) {
        Ok(outcome) => outcome.config,
        Err(_) => Config::default(),
    }
}

struct Audio {
    _device: MixerDeviceSink,
    player: Player,
}

impl Audio {
    fn start(config: &Config, tone: &str) -> Result<Self> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|error| anyhow!("no audio output device: {error}"))?;
        // The sink is dropped deliberately when the ring window closes.
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());
        player.set_volume(f32::from(config.settings.volume) / 100.0);

        let source_path = storage::resolve_tone(tone);
        if let Some(path) = source_path {
            match File::open(&path)
                .map_err(anyhow::Error::from)
                .and_then(|file| Decoder::try_from(file).map_err(anyhow::Error::from))
            {
                Ok(decoder) => player.append(decoder.repeat_infinite()),
                Err(error) => {
                    // A broken user-supplied file must not make an alarm silent.
                    eprintln!(
                        "pixel-ring: could not play tone {} ({error}); using the built-in beep",
                        path.display()
                    );
                    player.append(fallback_beep());
                }
            }
        } else {
            player.append(fallback_beep());
        }
        Ok(Self {
            _device: device,
            player,
        })
    }

    fn stop(&self) {
        self.player.stop();
    }
}

/// A generated beep guarantees that an alarm is never silent when a tone file
/// is missing.
fn fallback_beep() -> impl Source + Send + 'static {
    SineWave::new(880.0)
        .take_duration(Duration::from_millis(240))
        .amplify(0.18)
        .repeat_infinite()
}

struct RingApp {
    label: String,
    note: String,
    alarm_id: Option<String>,
    is_timer: bool,
    snooze_minutes: u32,
    audio: Option<Audio>,
    audio_error: Option<String>,
    snooze_error: Option<String>,
    theme: Theme,
    use_24h: bool,
    show_seconds: bool,
    /// The first frame asks the window manager to focus and raise the popup.
    /// This matters on X11, where a newly mapped window can otherwise appear
    /// behind the window that was focused when the alarm fired.
    focused: bool,
}

impl RingApp {
    fn snooze(&mut self, ctx: &egui::Context) {
        let Some(alarm_id) = &self.alarm_id else {
            return;
        };
        let request = Request::Snooze {
            alarm_id: alarm_id.clone(),
            minutes: self.snooze_minutes,
        };
        match ipc::send_request(&request) {
            Ok(Response::Ok) => {
                if let Some(audio) = &self.audio {
                    audio.stop();
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Ok(Response::Error(message)) => {
                self.snooze_error = Some(format!("Could not snooze: {message}"));
            }
            Ok(other) => {
                self.snooze_error = Some(format!("Unexpected daemon reply: {other:?}"));
            }
            Err(error) => {
                self.snooze_error = Some(format!(
                    "Daemon is not reachable ({error}). Dismiss or start pixel-alarmd."
                ));
            }
        }
    }

    fn dismiss(&self, ctx: &egui::Context) {
        if let Some(audio) = &self.audio {
            audio.stop();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for RingApp {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let palette = Palette::for_theme(self.theme);
        apply_style(&ctx, palette, self.theme);

        if !self.focused {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                egui::WindowLevel::AlwaysOnTop,
            ));
            self.focused = true;
        }

        let now = worldtime::local_snapshot(jiff::Timestamp::now());
        let clock = now.clock(self.use_24h, self.show_seconds);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg)
                    .inner_margin(18.0)
                    .stroke(egui::Stroke::new(2.0, palette.border)),
            )
            .show(root, |ui| {
                // Reserve a fixed strip for the actions so they stay visible
                // even when a long note needs to scroll.
                let action_height = 66.0;
                let body_height = (ui.available_height() - action_height).max(0.0);
                egui::ScrollArea::vertical()
                    .id_salt("ring-body")
                    .max_height(body_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("!! ALARM !!")
                                    .color(palette.accent)
                                    .size(20.0)
                                    .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(clock)
                                            .color(palette.muted)
                                            .size(15.0)
                                            .monospace(),
                                    );
                                },
                            );
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(10.0);

                        ui.label(
                            egui::RichText::new(&self.label)
                                .color(palette.text)
                                .size(27.0),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(if self.is_timer {
                                "Your timer finished"
                            } else {
                                "Time to wake up"
                            })
                            .color(palette.muted)
                            .size(13.0),
                        );

                        if !self.note.trim().is_empty() {
                            ui.add_space(10.0);
                            egui::Frame::NONE
                                .fill(palette.panel)
                                .stroke(egui::Stroke::new(2.0, palette.border))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&self.note)
                                                .color(palette.text)
                                                .size(14.0),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        if let Some(error) = &self.audio_error {
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(format!("Audio unavailable: {error}"))
                                    .color(palette.warning)
                                    .size(12.0),
                            );
                        }
                        if let Some(error) = &self.snooze_error {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new(error).color(palette.warning).size(12.0));
                        }
                    });

                let remaining = ui.available_height();
                if remaining > action_height {
                    ui.add_space(remaining - action_height);
                }
                ui.label(
                    egui::RichText::new(if !self.is_timer && self.alarm_id.is_some() {
                        "S = snooze  ·  Esc = dismiss"
                    } else {
                        "Esc = dismiss"
                    })
                    .color(palette.muted)
                    .size(11.0),
                );
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if !self.is_timer && self.alarm_id.is_some() {
                        let snooze = pixel_button(
                            ui,
                            format!("SNOOZE {}m", self.snooze_minutes),
                            palette.accent,
                            palette.bg,
                        );
                        if snooze.clicked() {
                            self.snooze(&ctx);
                        }
                    }
                    let dismiss =
                        pixel_button(ui, "DISMISS".to_owned(), palette.warning, palette.bg);
                    if dismiss.clicked() {
                        self.dismiss(&ctx);
                    }
                });
            });

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.dismiss(&ctx);
        }
        if !self.is_timer
            && self.alarm_id.is_some()
            && ctx.input(|input| input.key_pressed(egui::Key::S))
        {
            self.snooze(&ctx);
        }

        // One repaint per second keeps the small clock live without spinning.
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

fn pixel_button(
    ui: &mut egui::Ui,
    text: String,
    fill: egui::Color32,
    text_color: egui::Color32,
) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(text)
                .color(text_color)
                .size(15.0)
                .strong(),
        )
        .fill(fill)
        .stroke(egui::Stroke::new(2.0, fill))
        .corner_radius(0)
        .min_size(egui::vec2(132.0, 40.0)),
    )
}

#[derive(Clone, Copy)]
struct Palette {
    bg: egui::Color32,
    panel: egui::Color32,
    border: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    warning: egui::Color32,
}

impl Palette {
    fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                bg: egui::Color32::from_rgb(11, 16, 38),
                panel: egui::Color32::from_rgb(17, 25, 54),
                border: egui::Color32::from_rgb(42, 58, 106),
                text: egui::Color32::from_rgb(232, 241, 255),
                muted: egui::Color32::from_rgb(125, 139, 179),
                accent: egui::Color32::from_rgb(57, 255, 136),
                warning: egui::Color32::from_rgb(255, 92, 122),
            },
            Theme::Light => Self {
                bg: egui::Color32::from_rgb(244, 241, 232),
                panel: egui::Color32::from_rgb(255, 253, 244),
                border: egui::Color32::from_rgb(43, 43, 43),
                text: egui::Color32::from_rgb(20, 20, 20),
                muted: egui::Color32::from_rgb(90, 90, 90),
                accent: egui::Color32::from_rgb(0, 122, 94),
                warning: egui::Color32::from_rgb(194, 24, 91),
            },
        }
    }
}

fn install_fonts(ctx: &egui::Context) {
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

fn apply_style(ctx: &egui::Context, palette: Palette, theme: Theme) {
    let theme = match theme {
        Theme::Dark => egui::Theme::Dark,
        Theme::Light => egui::Theme::Light,
    };
    ctx.set_theme(match theme {
        egui::Theme::Dark => egui::ThemePreference::Dark,
        egui::Theme::Light => egui::ThemePreference::Light,
    });

    let mut visuals = match theme {
        egui::Theme::Dark => egui::Visuals::dark(),
        egui::Theme::Light => egui::Visuals::light(),
    };
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.bg;
    visuals.window_stroke = egui::Stroke::new(2.0, palette.border);
    visuals.window_corner_radius = 0.into();
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.extreme_bg_color = palette.panel;
    visuals.faint_bg_color = palette.panel;
    visuals.override_text_color = Some(palette.text);
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke = egui::Stroke::new(1.0, palette.bg);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.warning;

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = 0.into();
        widget.bg_stroke = egui::Stroke::new(2.0, palette.border);
        widget.fg_stroke = egui::Stroke::new(1.0, palette.text);
    }
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.weak_bg_fill = palette.panel;
    visuals.widgets.inactive.bg_fill = palette.panel;
    visuals.widgets.inactive.weak_bg_fill = palette.panel;
    visuals.widgets.hovered.bg_fill = palette.panel;
    visuals.widgets.hovered.weak_bg_fill = palette.border;
    visuals.widgets.active.bg_fill = palette.border;
    visuals.widgets.active.weak_bg_fill = palette.border;
    visuals.widgets.open.bg_fill = palette.panel;
    visuals.widgets.open.weak_bg_fill = palette.panel;

    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);

    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(10.0, 6.0);
            style.text_styles.insert(
                egui::TextStyle::Body,
                egui::FontId::new(15.0, egui::FontFamily::Proportional),
            );
            style.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::new(15.0, egui::FontFamily::Proportional),
            );
            style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new(22.0, egui::FontFamily::Proportional),
            );
            style.text_styles.insert(
                egui::TextStyle::Small,
                egui::FontId::new(11.0, egui::FontFamily::Proportional),
            );
        });
    }
}
