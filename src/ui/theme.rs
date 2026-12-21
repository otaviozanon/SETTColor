use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke};

/// Brand accent, kept for the SETTColor wordmark.
pub const GOLD: Color32 = Color32::from_rgb(212, 175, 55);

// Windows 11 (WinUI) dark palette.
pub const ACCENT: Color32 = Color32::from_rgb(96, 205, 255);
pub const CAUTION: Color32 = Color32::from_rgb(252, 225, 0);
pub const DANGER: Color32 = Color32::from_rgb(196, 43, 28);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(232, 76, 61);
pub const SUCCESS: Color32 = Color32::from_rgb(15, 123, 15);
pub const MUTED: Color32 = Color32::from_rgb(160, 160, 160);
pub const CONTROL: Color32 = Color32::from_rgb(45, 45, 45);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(56, 56, 56);
pub const BORDER: Color32 = Color32::from_rgb(58, 58, 58);

const PANEL: Color32 = Color32::from_rgb(32, 32, 32);
const WINDOW: Color32 = Color32::from_rgb(44, 44, 44);
const INPUT: Color32 = Color32::from_rgb(28, 28, 28);
const FAINT: Color32 = Color32::from_rgb(40, 40, 40);
const ACTIVE_FILL: Color32 = Color32::from_rgb(64, 64, 64);
const ACTIVE_STROKE: Color32 = Color32::from_rgb(90, 90, 90);
const HOVER_STROKE: Color32 = Color32::from_rgb(77, 77, 77);

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = PANEL;
    visuals.window_fill = WINDOW;
    visuals.extreme_bg_color = INPUT;
    visuals.faint_bg_color = FAINT;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::BLACK);

    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);

    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CONTROL_HOVER;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, HOVER_STROKE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = ACTIVE_FILL;
    visuals.widgets.active.weak_bg_fill = ACTIVE_FILL;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACTIVE_STROKE);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = CONTROL_HOVER;
    visuals.widgets.open.weak_bg_fill = CONTROL_HOVER;
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, HOVER_STROKE);
    visuals.widgets.open.corner_radius = CornerRadius::same(4);
    visuals.widgets.open.expansion = 0.0;

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 5.0);
    style.spacing.button_padding = egui::vec2(9.0, 4.0);
    style.spacing.interact_size = egui::vec2(24.0, 22.0);
    style.spacing.slider_width = 140.0;
    style.spacing.slider_rail_height = 4.0;
    style.spacing.indent = 14.0;
    style.spacing.combo_width = 120.0;

    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(17.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(12.0));

    ctx.set_style(style);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "segoe-ui".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe-ui".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("segoe-ui".to_owned());
    }

    ctx.set_fonts(fonts);
}
