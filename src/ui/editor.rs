use super::i18n::{self, Strings};
use super::{App, Selection, theme};
use crate::model::{ALL_PRESETS, Attr, DRIVER_ATTRS, Display, GAMMA_ATTRS, Preset, Range};
use crate::win::resolution::Win32Resolution;
use crate::worker::{Command, ProfileRef};
use eframe::egui;
use egui::{Color32, RichText};

impl App<'_> {
    pub(super) fn detail(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(error) = &self.init_error {
                ui.add_space(20.0);
                ui.heading(self.strings.no_gpu);
                ui.add_space(8.0);
                ui.label(error);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button(self.strings.copy_diagnostics).clicked() {
                        ui.ctx().copy_text(self.diagnostics.clone());
                    }
                    if ui.button(self.strings.view_log).clicked() {
                        self.open_log();
                    }
                });
                return;
            }
            if !self.state.hotkey_ok {
                ui.label(RichText::new(self.strings.hotkey_failed).color(theme::GOLD));
            }
            if self.state.displays.iter().any(|d| d.display.primary) {
                egui::TopBottomPanel::bottom("primary_legend").show_inside(ui, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.strings.primary_legend)
                                .small()
                                .color(theme::MUTED),
                        );
                    });
                });
            }
            match self.selection {
                Selection::Desktop => self.editor(ui, ProfileRef::Desktop),
                Selection::Profile(index) if index < self.state.config.profiles.len() => {
                    self.editor(ui, ProfileRef::Index(index));
                }
                Selection::Profile(_) => self.selection = Selection::Desktop,
            }
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui, target: ProfileRef) {
        let strings = self.strings;
        let name = match target {
            ProfileRef::Desktop => strings.desktop.to_string(),
            ProfileRef::Index(index) => self.state.config.profiles[index].name.clone(),
        };

        ui.add_space(4.0);
        ui.heading(name.to_uppercase());

        if let ProfileRef::Index(index) = target {
            let mut new_name = name;
            ui.horizontal(|ui| {
                ui.label(strings.name);
                if ui.text_edit_singleline(&mut new_name).changed() {
                    self.state.config.profiles[index].name = new_name;
                    self.send(Command::UpsertProfile(
                        self.state.config.profiles[index].clone(),
                    ));
                }
            });
        }
        ui.add_space(4.0);

        if self.state.displays.is_empty() {
            ui.label(strings.loading);
            return;
        }
        let selected = self.selected_monitor.min(self.state.displays.len() - 1);
        let device = self.state.displays[selected].display.device.clone();

        ui.horizontal(|ui| {
            if let ProfileRef::Index(index) = target {
                self.resolution_toggle(ui, index, &device);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.preset_combo(ui, target);
                ui.label(RichText::new(strings.preset).small().color(theme::MUTED));
            });
        });
        ui.horizontal(|ui| {
            // Same fixed height for both combo boxes regardless of text metrics.
            ui.spacing_mut().interact_size.y = 24.0;
            if let ProfileRef::Index(index) = target {
                self.resolution_combo(ui, index, &device);
            }
            self.monitor_combo(ui, selected);
        });

        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        let caps = self.state.displays[self.selected_monitor]
            .display
            .caps
            .clone();
        egui::ScrollArea::vertical()
            .id_salt("attrs")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for attr in DRIVER_ATTRS {
                    if let Some(range) = caps.range(attr) {
                        self.attr_row(ui, target, attr, range);
                    }
                }
                if caps.supports(Attr::Midtones) {
                    egui::CollapsingHeader::new(
                        RichText::new(strings.advanced).small().color(theme::MUTED),
                    )
                    .id_salt("advanced")
                    .default_open(!caps.has_driver_attrs())
                    .show(ui, |ui| {
                        for attr in GAMMA_ATTRS {
                            if let Some(range) = caps.range(attr) {
                                self.attr_row(ui, target, attr, range);
                            }
                        }
                    });
                }
                if !self.state.warnings.is_empty() {
                    ui.add_space(8.0);
                    ui.separator();
                    for warning in &self.state.warnings {
                        ui.label(RichText::new(format!("(!) {warning}")).color(theme::GOLD));
                    }
                }
            });
    }

    fn resolution_toggle(&mut self, ui: &mut egui::Ui, index: usize, device: &str) {
        let mut enabled = self.state.config.profiles[index].resolution.is_some();
        if ui
            .checkbox(&mut enabled, self.strings.resolution_switch)
            .changed()
        {
            self.state.config.profiles[index].resolution = if enabled {
                Win32Resolution::current_mode(device).ok()
            } else {
                None
            };
            self.send(Command::UpsertProfile(
                self.state.config.profiles[index].clone(),
            ));
        }
    }

    fn resolution_combo(&mut self, ui: &mut egui::Ui, index: usize, device: &str) {
        let Some(current_mode) = self.state.config.profiles[index].resolution else {
            return;
        };
        let modes = self.mode_cache(device);
        let mut selected_mode = current_mode;
        let label = |w: u32, h: u32, r: u32| format!("{w}x{h} @ {r} Hz");
        egui::ComboBox::from_id_salt("resolution")
            .width(180.0)
            .selected_text(
                RichText::new(label(
                    current_mode.width,
                    current_mode.height,
                    current_mode.refresh,
                ))
                .size(12.0),
            )
            .show_ui(ui, |ui| {
                for mode in modes {
                    let text = label(mode.width, mode.height, mode.refresh);
                    if ui.selectable_label(*mode == selected_mode, text).clicked() {
                        selected_mode = *mode;
                    }
                }
            });
        if selected_mode != current_mode {
            self.state.config.profiles[index].resolution = Some(selected_mode);
            self.send(Command::UpsertProfile(
                self.state.config.profiles[index].clone(),
            ));
        }
    }

    fn preset_combo(&mut self, ui: &mut egui::Ui, target: ProfileRef) {
        let strings = self.strings;
        let mut chosen = None;
        egui::ComboBox::from_id_salt("preset")
            .width(110.0)
            .selected_text(RichText::new(strings.preset_pick).size(12.0))
            .show_ui(ui, |ui| {
                for preset in ALL_PRESETS {
                    if ui
                        .selectable_label(false, i18n::preset_name(strings, preset))
                        .clicked()
                    {
                        chosen = Some(preset);
                    }
                }
            });
        if let Some(preset) = chosen {
            self.apply_preset(target, preset);
        }
    }

    fn apply_preset(&mut self, target: ProfileRef, preset: Preset) {
        let changes: Vec<(String, Attr, i32)> = self
            .state
            .displays
            .iter()
            .flat_map(|state| {
                let device = state.display.device.clone();
                preset
                    .values_for(&state.display.caps)
                    .into_iter()
                    .map(move |(attr, value)| (device.clone(), attr, value))
            })
            .collect();
        for (device, attr, value) in changes {
            self.set_local_color(target, &device, attr, value);
            self.send(Command::SetColor {
                profile: target,
                device,
                attr,
                value,
            });
        }
    }

    fn monitor_combo(&mut self, ui: &mut egui::Ui, mut selected: usize) {
        let strings = self.strings;
        let displays = &self.state.displays;
        let mut order: Vec<usize> = (0..displays.len()).collect();
        order.sort_by_key(|&index| !displays[index].display.primary);
        egui::ComboBox::from_id_salt("monitor_select")
            .width(180.0)
            .selected_text(
                RichText::new(monitor_label(
                    strings,
                    selected,
                    &displays[selected].display,
                ))
                .size(12.0),
            )
            .show_ui(ui, |ui| {
                for index in order {
                    let label = monitor_label(strings, index, &displays[index].display);
                    if ui.selectable_label(selected == index, label).clicked() {
                        selected = index;
                    }
                }
            });
        self.selected_monitor = selected;
    }

    fn stored_value(&self, target: ProfileRef, device: &str, attr: Attr) -> Option<i32> {
        let desktop = || {
            self.state
                .config
                .desktop
                .colors
                .get(device)
                .and_then(|values| values.get(&attr))
                .copied()
        };
        match target {
            ProfileRef::Desktop => desktop(),
            ProfileRef::Index(index) => self
                .state
                .config
                .profiles
                .get(index)
                .and_then(|p| p.colors.get(device))
                .and_then(|values| values.get(&attr))
                .copied()
                .or_else(desktop),
        }
    }

    fn attr_row(&mut self, ui: &mut egui::Ui, target: ProfileRef, attr: Attr, range: Range) {
        let strings = self.strings;
        let display_state = &self.state.displays[self.selected_monitor];
        let device = display_state.display.device.clone();
        let mut value = self
            .stored_value(target, &device, attr)
            .or_else(|| display_state.current.get(&attr).copied())
            .unwrap_or(range.default);
        let mut changed_value = None;
        ui.horizontal(|ui| {
            ui.add_sized(
                [70.0, 18.0],
                egui::Label::new(i18n::attr_name(strings, attr)),
            );
            let slider_changed = ui
                .scope(|ui| {
                    ui.spacing_mut().interact_size.y = 14.0;
                    ui.add(
                        egui::Slider::new(&mut value, range.min..=range.max)
                            .step_by(range.step.max(1) as f64)
                            .show_value(false),
                    )
                })
                .inner
                .changed();
            if slider_changed {
                changed_value = Some(value);
            }

            let mut drag_value = value;
            let drag_response = ui
                .allocate_ui_with_layout(
                    egui::vec2(42.0, 18.0),
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        ui.spacing_mut().interact_size.x = 42.0;
                        ui.add(
                            egui::DragValue::new(&mut drag_value)
                                .range(range.min..=range.max)
                                .speed(range.step.max(1) as f64),
                        )
                    },
                )
                .inner;
            if drag_response.changed() {
                value = drag_value;
                changed_value = Some(value);
            }

            ui.allocate_ui_with_layout(
                egui::vec2(30.0, 16.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(
                        RichText::new(format!("{}%", crate::model::percent(value, &range)))
                            .small()
                            .color(Color32::GRAY),
                    );
                },
            );

            let gap = (ui.available_width() - 54.0).max(0.0);
            ui.add_space(gap);
            let default_button = egui::Button::new(RichText::new(strings.default_value).size(11.0));
            if ui.add_sized([50.0, 18.0], default_button).clicked() {
                changed_value = Some(range.default);
            }
        });
        if let Some(value) = changed_value {
            self.set_local_color(target, &device, attr, value);
            self.send(Command::SetColor {
                profile: target,
                device,
                attr,
                value,
            });
        }
    }
}

fn monitor_label(strings: &Strings, index: usize, display: &Display) -> String {
    let primary = if display.primary { " *" } else { "" };
    format!(
        "{} {} · {}{}",
        strings.monitor,
        index + 1,
        display.name,
        primary
    )
}
