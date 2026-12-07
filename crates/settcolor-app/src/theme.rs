use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke};

pub const ACCENT: Color32 = Color32::from_rgb(212, 175, 55);
pub const DANGER: Color32 = Color32::from_rgb(248, 81, 73);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(255, 123, 114);
pub const MUTED: Color32 = Color32::from_rgb(139, 148, 158);
pub const GOLD: Color32 = Color32::from_rgb(212, 175, 55);

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = Color32::from_rgb(20, 22, 27);
    visuals.window_fill = Color32::from_rgb(26, 28, 34);
    visuals.extreme_bg_color = Color32::from_rgb(15, 17, 21);
    visuals.faint_bg_color = Color32::from_rgb(30, 33, 40);
    visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(42, 46, 55));
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgb(212, 175, 55);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(24, 20, 8));

    visuals.widgets.noninteractive.bg_fill = visuals.panel_fill;
    visuals.widgets.noninteractive.fg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(228, 231, 238));
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(42, 46, 55));

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(34, 37, 45);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(34, 37, 45);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(208, 213, 222));
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(48, 52, 62));
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(43, 47, 57);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(43, 47, 57);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(70, 76, 90));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = Color32::from_rgb(52, 57, 69);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(52, 57, 69);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(86, 94, 110));
    visuals.widgets.active.corner_radius = CornerRadius::same(5);
    visuals.widgets.active.expansion = 0.0;

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 5.0);
    style.spacing.button_padding = egui::vec2(9.0, 4.0);
    style.spacing.interact_size = egui::vec2(24.0, 22.0);
    style.spacing.slider_width = 150.0;
    style.spacing.slider_rail_height = 4.0;
    style.spacing.indent = 14.0;
    style.spacing.combo_width = 120.0;

    let semibold: FontFamily = FontFamily::Name("semibold".into());
    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::new(17.0, semibold.clone()),
    );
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

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
        fonts.font_data.insert(
            "segoe-ui-semibold".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        fonts.families.insert(
            FontFamily::Name("semibold".into()),
            vec!["segoe-ui-semibold".to_owned(), "segoe-ui".to_owned()],
        );
    }

    if !fonts
        .families
        .contains_key(&FontFamily::Name("semibold".into()))
    {
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), fallback);
    }

    ctx.set_fonts(fonts);
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
