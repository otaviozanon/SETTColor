use super::widgets::{self, Icon};
use super::{App, Selection, theme};
use crate::worker::Command;
use eframe::egui;
use egui::{Color32, RichText};

impl App<'_> {
    pub(super) fn sidebar(&mut self, ctx: &egui::Context) {
        let strings = self.strings;
        egui::SidePanel::left("sidebar")
            .exact_width(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin {
                    left: 8,
                    right: 10,
                    top: 8,
                    bottom: 8,
                }),
            )
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("sidebar_bottom")
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                            ui.add_space(4.0);
                            if widgets::icon_button(ui, Icon::Settings, strings.settings) {
                                self.open_settings();
                            }
                            if widgets::icon_button(ui, Icon::Moon, strings.night_mode) {
                                self.open_night();
                            }
                            if widgets::icon_button(ui, Icon::List, strings.processes) {
                                self.refresh_processes();
                                self.show_processes = true;
                            }
                            if widgets::icon_button(ui, Icon::Plus, strings.add_app) {
                                self.pick_file();
                            }
                            ui.separator();
                            self.warning_badge(ui);
                        });
                    });
                ui.add_space(2.0);
                self.header(ui);
                ui.label(RichText::new(&self.gpu_label).small().color(theme::MUTED));
                ui.add_space(2.0);
                ui.separator();
                ui.label(
                    RichText::new(strings.general.to_uppercase())
                        .small()
                        .color(Color32::GRAY),
                );
                if ui
                    .selectable_label(
                        self.selection == Selection::Desktop,
                        format!("• {}", strings.desktop),
                    )
                    .clicked()
                {
                    self.selection = Selection::Desktop;
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.set_height(18.0);
                    ui.label(
                        RichText::new(strings.profiles.to_uppercase())
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(8.0);
                        if widgets::icon_only_button_boxed(
                            ui,
                            Icon::Plus,
                            strings.add_app,
                            theme::MUTED,
                            theme::GOLD,
                        ) {
                            self.pick_file();
                        }
                    });
                });
                self.profile_list(ui);
                let rect = ui.max_rect();
                ui.painter().vline(
                    rect.right() + 2.5,
                    ui.clip_rect().y_range(),
                    egui::Stroke::new(1.0_f32, Color32::BLACK),
                );
            });
    }

    fn warning_badge(&mut self, ui: &mut egui::Ui) {
        let count = self.state.warnings.len() + usize::from(self.local_warning.is_some());
        if count == 0 {
            return;
        }
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), egui::Sense::click());
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.strings.view_log)
            .clicked()
        {
            self.open_log();
        }
        widgets::paint_icon(
            ui.painter(),
            egui::Rect::from_min_size(
                egui::pos2(rect.min.x + 3.0, rect.min.y + 3.0),
                egui::vec2(14.0, 14.0),
            ),
            Icon::Warning,
            theme::GOLD,
        );
        ui.painter().text(
            egui::pos2(rect.min.x + 22.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("{} ({})", self.strings.warnings, count),
            egui::FontId::proportional(11.0),
            theme::GOLD,
        );
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(RichText::new("SETT").font(egui::FontId::proportional(20.0)));
            ui.label(
                RichText::new("Color")
                    .font(egui::FontId::proportional(20.0))
                    .color(theme::GOLD),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(2.0);
                let (boost_text, fill) = if self.state.boost {
                    (strings.boost_on, Color32::from_rgb(22, 101, 52))
                } else {
                    (strings.boost_off, Color32::from_rgb(87, 35, 35))
                };
                let response = ui.add_sized(
                    [44.0, 20.0],
                    egui::Button::new(RichText::new(boost_text).size(11.0).color(Color32::WHITE))
                        .fill(fill),
                );
                if response.on_hover_text(strings.boost_hint).clicked() {
                    self.send(Command::ToggleBoost);
                }
            });
        });
    }

    fn profile_list(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        let list_height = ui.available_height().max(80.0);
        // Thin bar in a reserved strip at the sidebar edge, clear of the trash button.
        ui.style_mut().spacing.scroll.floating_allocated_width = 8.0;
        ui.style_mut().spacing.scroll.bar_width = 4.0;
        egui::ScrollArea::vertical()
            .id_salt("profiles")
            .max_height(list_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if self.state.config.profiles.is_empty() {
                    ui.label(
                        RichText::new(strings.no_profiles)
                            .small()
                            .color(Color32::GRAY),
                    );
                    return;
                }
                for index in 0..self.state.config.profiles.len() {
                    let profile = &self.state.config.profiles[index];
                    let name = profile.name.to_uppercase();
                    let path = profile.path.clone();
                    let icon = self.icon_for(ui.ctx(), &path);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.horizontal(|ui| {
                            if let Some(texture) = &icon.texture {
                                ui.add(
                                    egui::Image::new(texture)
                                        .fit_to_exact_size(egui::vec2(16.0, 16.0)),
                                );
                            } else if icon.missing {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(16.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                widgets::paint_icon(
                                    ui.painter(),
                                    rect.shrink(1.0),
                                    Icon::Warning,
                                    theme::GOLD,
                                );
                            } else {
                                ui.label("•");
                            }
                            let selected = self.selection == Selection::Profile(index);
                            let width = (ui.available_width() - 22.0).max(40.0);
                            let label = ui.add_sized(
                                [width, 18.0],
                                egui::SelectableLabel::new(
                                    selected,
                                    RichText::new(name).size(12.0),
                                ),
                            );
                            if label.clicked() {
                                self.selection = Selection::Profile(index);
                            }
                            if widgets::icon_only_button(
                                ui,
                                Icon::Trash,
                                strings.remove,
                                theme::DANGER,
                                theme::DANGER_HOVER,
                            ) {
                                self.confirm_remove = Some(index);
                            }
                        });
                    });
                }
            });
    }
}
