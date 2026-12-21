use super::theme;
use eframe::egui;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind};

pub enum Icon {
    Settings,
    Plus,
    List,
    Warning,
    Trash,
    Moon,
    Monitor,
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 23.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });

    let keyboard = response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
        });
    let clicked = response.clicked() || keyboard;

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let background = if response.hovered() || response.is_pointer_button_down_on() {
            visuals.bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 4.0, background);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                4.0,
                Stroke::new(1.0_f32, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let color = visuals.fg_stroke.color;
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.min.x + 14.0, rect.center().y),
            egui::vec2(12.0, 12.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, color);
        ui.painter().text(
            egui::pos2(rect.min.x + 27.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.5),
            color,
        );
    }

    clicked
}

pub fn icon_only_button(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    normal: Color32,
    hover: Color32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });

    let keyboard = response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
        });
    let clicked = response.clicked() || keyboard;

    if ui.is_rect_visible(rect) {
        let color = if response.hovered() { hover } else { normal };
        paint_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), egui::vec2(14.0, 14.0)),
            icon,
            color,
        );
    }
    response.on_hover_text(tooltip);
    clicked
}

pub fn icon_only_button_boxed(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    normal: Color32,
    hover: Color32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });
    let clicked = response.clicked();
    if ui.is_rect_visible(rect) {
        let background = if response.hovered() {
            theme::CONTROL_HOVER
        } else {
            theme::CONTROL
        };
        ui.painter().rect_filled(rect, 4.0, background);
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0_f32, theme::BORDER),
            StrokeKind::Inside,
        );
        let color = if response.hovered() { hover } else { normal };
        paint_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), egui::vec2(12.0, 12.0)),
            icon,
            color,
        );
    }
    response.on_hover_text(tooltip);
    clicked
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width() / 14.0;
    let stroke = Stroke::new((1.4_f32 * scale).max(1.0), color);
    let point = |x: f32, y: f32| egui::pos2(rect.min.x + x * scale, rect.min.y + y * scale);

    match icon {
        Icon::Settings => {
            for (y, knob_x) in [(4.0, 5.5), (8.0, 9.0), (12.0, 6.5)] {
                painter.line_segment([point(1.5, y), point(12.5, y)], stroke);
                painter.circle_filled(point(knob_x, y), 1.6 * scale, color);
            }
        }
        Icon::Plus => {
            painter.line_segment([point(7.0, 2.5), point(7.0, 11.5)], stroke);
            painter.line_segment([point(2.5, 7.0), point(11.5, 7.0)], stroke);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                painter.circle_filled(point(2.6, y), 1.1 * scale, color);
                painter.line_segment([point(5.6, y), point(12.5, y)], stroke);
            }
        }
        Icon::Warning => {
            painter.line_segment([point(7.0, 2.0), point(12.5, 12.0)], stroke);
            painter.line_segment([point(12.5, 12.0), point(1.5, 12.0)], stroke);
            painter.line_segment([point(1.5, 12.0), point(7.0, 2.0)], stroke);
            painter.line_segment([point(7.0, 6.0), point(7.0, 9.0)], stroke);
            painter.circle_filled(point(7.0, 10.7), 0.9 * scale, color);
        }
        Icon::Moon => {
            // Crescent outline: arcs of two overlapping circles between their intersections.
            let outer = (0..=10).map(|i| {
                let angle = (47.6 + 236.7 * (i as f32 / 10.0)).to_radians();
                point(7.0, 7.0) + egui::vec2(angle.cos(), angle.sin()) * (5.0 * scale)
            });
            let inner = (0..=10).map(|i| {
                let angle = (254.7 - 177.5 * (i as f32 / 10.0)).to_radians();
                point(9.4, 6.4) + egui::vec2(angle.cos(), angle.sin()) * (4.4 * scale)
            });
            painter.add(egui::Shape::closed_line(
                outer.chain(inner).collect(),
                stroke,
            ));
        }
        Icon::Monitor => {
            painter.rect_stroke(
                Rect::from_min_max(point(1.5, 2.5), point(12.5, 10.0)),
                1.0 * scale,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([point(7.0, 10.0), point(7.0, 12.5)], stroke);
            painter.line_segment([point(4.0, 12.5), point(10.0, 12.5)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([point(2.5, 4.0), point(11.5, 4.0)], stroke);
            painter.line_segment([point(5.5, 2.5), point(8.5, 2.5)], stroke);
            painter.rect_stroke(
                Rect::from_min_max(point(3.5, 4.0), point(10.5, 12.0)),
                1.5 * scale,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([point(6.0, 6.0), point(6.0, 10.0)], stroke);
            painter.line_segment([point(8.0, 6.0), point(8.0, 10.0)], stroke);
        }
    }
}
