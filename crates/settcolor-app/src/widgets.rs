use crate::theme;
use eframe::egui;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind};

pub enum Icon {
    Settings,
    Plus,
    List,
    Warning,
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 25.0), Sense::click());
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
        ui.painter().rect_filled(rect, 5.0, background);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                5.0,
                Stroke::new(1.0_f32, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let color = visuals.fg_stroke.color;
        let icon_rect = Rect::from_center_size(
            egui::pos2(rect.min.x + 16.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, color);
        ui.painter().text(
            egui::pos2(rect.min.x + 31.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.0),
            color,
        );
    }

    clicked
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let point = |x: f32, y: f32| egui::pos2(rect.min.x + x, rect.min.y + y);

    match icon {
        Icon::Settings => {
            for (y, knob_x) in [(4.0, 5.5), (8.0, 9.0), (12.0, 6.5)] {
                painter.line_segment([point(1.5, y), point(12.5, y)], stroke);
                painter.circle_filled(point(knob_x, y), 1.6, color);
            }
        }
        Icon::Plus => {
            painter.line_segment([point(7.0, 2.5), point(7.0, 11.5)], stroke);
            painter.line_segment([point(2.5, 7.0), point(11.5, 7.0)], stroke);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                painter.circle_filled(point(2.6, y), 1.1, color);
                painter.line_segment([point(5.6, y), point(12.5, y)], stroke);
            }
        }
        Icon::Warning => {
            painter.line_segment([point(7.0, 2.0), point(12.5, 12.0)], stroke);
            painter.line_segment([point(12.5, 12.0), point(1.5, 12.0)], stroke);
            painter.line_segment([point(1.5, 12.0), point(7.0, 2.0)], stroke);
            painter.line_segment([point(7.0, 6.0), point(7.0, 9.0)], stroke);
            painter.circle_filled(point(7.0, 10.7), 0.9, color);
        }
    }
}
