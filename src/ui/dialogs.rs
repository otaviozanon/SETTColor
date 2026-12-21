use super::widgets::{self, Icon};
use super::{App, HotkeySlot, Selection, SettingsTab, i18n, theme};
use crate::config::{GpuChoice, Language};
use crate::logging;
use crate::win::autostart;
use crate::win::resolution::Win32Resolution;
use crate::worker::Command;
use eframe::egui;
use egui::{Color32, RichText};

impl App<'_> {
    pub(super) fn open_settings(&mut self) {
        self.autostart_enabled = autostart::is_enabled();
        self.show_settings = true;
    }

    pub(super) fn open_night(&mut self) {
        self.show_night = true;
    }

    pub(super) fn open_icons(&mut self) {
        self.show_icons = true;
    }

    pub(super) fn icons_window(&mut self, ctx: &egui::Context) {
        if !self.show_icons {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        egui::Window::new(strings.icons_title)
            .open(&mut open)
            .resizable(false)
            .default_width(380.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| self.icons_tab(ui));
        self.show_icons = open;
    }

    fn icons_tab(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        ui.set_max_width(360.0);
        let mut enabled = self.state.config.icon_layouts_enabled;
        if ui.checkbox(&mut enabled, strings.icons_enable).changed() {
            self.state.config.icon_layouts_enabled = enabled;
            self.send(Command::SetIconLayouts(enabled));
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(strings.icons_hint)
                .small()
                .color(theme::MUTED),
        );
        ui.separator();
        let current = self
            .state
            .displays
            .iter()
            .find(|d| d.display.primary)
            .or_else(|| self.state.displays.first())
            .and_then(|d| Win32Resolution::current_mode(&d.display.device).ok());
        if let Some(mode) = current {
            ui.label(format!(
                "{}: {}x{} @ {} Hz",
                strings.icons_current, mode.width, mode.height, mode.refresh
            ));
        }
        if ui.button(strings.icons_save_current).clicked() {
            self.send(Command::SaveIconLayout);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(strings.icons_saved).strong());
        ui.label(
            RichText::new(strings.icons_default_hint)
                .small()
                .color(theme::MUTED),
        );
        let layouts: Vec<(String, usize)> = self
            .state
            .config
            .icon_layouts
            .iter()
            .map(|(key, values)| (key.clone(), values.len()))
            .collect();
        if layouts.is_empty() {
            ui.label(
                RichText::new(strings.icons_none)
                    .small()
                    .color(theme::MUTED),
            );
            return;
        }
        let default_key = self.state.config.default_icon_resolution.clone();
        let mut remove = None;
        let mut default_change = None;
        for (key, count) in layouts {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&key).monospace());
                ui.label(
                    RichText::new(format!("— {count} {}", strings.icons_count))
                        .small()
                        .color(theme::MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_only_button(
                        ui,
                        Icon::Trash,
                        strings.remove,
                        theme::DANGER,
                        theme::DANGER_HOVER,
                    ) {
                        remove = Some(key.clone());
                    }
                    ui.add_space(4.0);
                    let mut is_default = default_key.as_deref() == Some(key.as_str());
                    if ui.checkbox(&mut is_default, strings.icons_default).changed() {
                        default_change = Some(if is_default {
                            Some(key.clone())
                        } else {
                            None
                        });
                    }
                });
            });
        }
        if let Some(key) = remove {
            self.send(Command::RemoveIconLayout(key));
        }
        if let Some(key) = default_change {
            self.send(Command::SetDefaultIconResolution(key));
        }
    }

    pub(super) fn night_window(&mut self, ctx: &egui::Context) {
        if !self.show_night {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        egui::Window::new(strings.night_mode)
            .open(&mut open)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| self.night_tab(ui));
        self.show_night = open;
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        self.handle_hotkey_capture(ctx);
        let strings = self.strings;
        let mut open = true;
        egui::Window::new(strings.settings)
            .open(&mut open)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (SettingsTab::General, strings.general),
                        (SettingsTab::Shortcuts, strings.shortcuts),
                        (SettingsTab::Data, strings.tab_data),
                    ] {
                        ui.selectable_value(&mut self.settings_tab, tab, label);
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| match self.settings_tab {
                        SettingsTab::General => self.general_tab(ui),
                        SettingsTab::Shortcuts => {
                            self.hotkey_row(ui, HotkeySlot::Toggle, strings.hotkey_toggle_label);
                            self.hotkey_row(ui, HotkeySlot::Cycle, strings.hotkey_cycle_label);
                            self.hotkey_row(ui, HotkeySlot::Compare, strings.hotkey_compare_label);
                        }
                        SettingsTab::Data => self.data_tab(ui),
                    });
                ui.separator();
                self.update_row(ui);
                if self.restart_needed {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(strings.restart_to_apply)
                                .small()
                                .color(theme::CAUTION),
                        );
                        let restart = egui::Button::new(
                            RichText::new(strings.restart_now).color(Color32::BLACK),
                        )
                        .fill(theme::ACCENT);
                        if ui.add(restart).clicked() {
                            self.restart_app(ctx);
                        }
                    });
                }
                if let Some(warning) = &self.local_warning {
                    ui.label(RichText::new(format!("(!) {warning}")).color(theme::CAUTION));
                }
            });
        self.show_settings = open;
    }

    fn general_tab(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        let mut affect_primary = self.state.config.affect_primary_only;
        let mut never_resolution = self.state.config.never_change_resolution;
        let mut language = self.state.config.language;
        let mut gpu = self.state.config.gpu;
        let mut autostart_checked = self.autostart_enabled;
        if ui
            .checkbox(&mut affect_primary, strings.primary_monitor_only)
            .changed()
            || ui
                .checkbox(&mut never_resolution, strings.never_change_resolution)
                .changed()
        {
            self.send(Command::SetGlobalFlags {
                affect_primary_only: affect_primary,
                never_change_resolution: never_resolution,
            });
        }
        let mut focus_delay = self.state.config.focus_delay_ms;
        ui.horizontal(|ui| {
            ui.label(strings.focus_delay)
                .on_hover_text(strings.focus_delay_hint);
            let response = ui.add(
                egui::DragValue::new(&mut focus_delay)
                    .range(0..=2000)
                    .speed(10)
                    .suffix(" ms"),
            );
            if response.on_hover_text(strings.focus_delay_hint).changed() {
                self.state.config.focus_delay_ms = focus_delay;
                self.send(Command::SetFocusDelay(focus_delay));
            }
        });
        let mut notifications = self.state.config.notifications;
        if ui
            .checkbox(&mut notifications, strings.notifications)
            .changed()
        {
            self.state.config.notifications = notifications;
            self.send(Command::SetNotifications(notifications));
        }
        if ui
            .checkbox(&mut autostart_checked, strings.autostart)
            .changed()
        {
            match autostart::set_enabled(autostart_checked) {
                Ok(()) => {
                    self.autostart_enabled = autostart_checked;
                    self.send(Command::SetAutostart(autostart_checked));
                }
                Err(e) => self.local_warning = Some(format!("Autostart: {e}")),
            }
        }
        ui.horizontal(|ui| {
            ui.label(strings.language);
            egui::ComboBox::from_id_salt("language")
                .selected_text(match language {
                    Language::Auto => strings.auto,
                    Language::PtBr => "Português (BR)",
                    Language::En => "English",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut language, Language::Auto, strings.auto);
                    ui.selectable_value(&mut language, Language::PtBr, "Português (BR)");
                    ui.selectable_value(&mut language, Language::En, "English");
                });
        });
        if language != self.state.config.language {
            self.send(Command::SetLanguage(language));
            self.strings = i18n::resolve(i18n::resolve_language(language));
        }
        ui.horizontal(|ui| {
            ui.label(strings.gpu);
            egui::ComboBox::from_id_salt("gpu")
                .selected_text(gpu_label(strings, gpu))
                .show_ui(ui, |ui| {
                    for choice in [
                        GpuChoice::Auto,
                        GpuChoice::Amd,
                        GpuChoice::Nvidia,
                        GpuChoice::Generic,
                    ] {
                        ui.selectable_value(&mut gpu, choice, gpu_label(strings, choice));
                    }
                });
        });
        if gpu != self.state.config.gpu {
            self.set_gpu(gpu);
        }
    }

    fn update_row(&mut self, ui: &mut egui::Ui) {
        use crate::update::{self, Status};
        let strings = self.strings;
        let status = update::status();
        let busy = matches!(status, Status::Checking | Status::Installing);
        let label = match &status {
            Status::Checking => strings.checking_update.to_string(),
            Status::Installing => strings.installing_update.to_string(),
            Status::Available(version) => format!("{} v{version}", strings.update_to),
            _ => strings.check_update.to_string(),
        };
        ui.horizontal(|ui| {
            let clicked = ui.add_enabled(!busy, egui::Button::new(label)).clicked();
            if clicked {
                let ctx = Some(ui.ctx().clone());
                let language = self.state.config.language;
                if matches!(status, Status::Available(_)) {
                    update::install_async(language, ctx);
                } else {
                    update::check_async(true, language, ctx);
                }
            }
            match &status {
                Status::UpToDate => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} (v{})",
                                strings.up_to_date,
                                env!("CARGO_PKG_VERSION")
                            ))
                            .small()
                            .color(theme::MUTED),
                        )
                        .selectable(false),
                    );
                }
                Status::Available(version) => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} v{version}", strings.update_available))
                                .small()
                                .color(theme::ACCENT),
                        )
                        .selectable(false),
                    );
                }
                Status::Failed(error) => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}: {error}", strings.update_failed))
                                .small()
                                .color(theme::DANGER),
                        )
                        .selectable(false),
                    );
                }
                _ => {}
            }
        });
    }

    fn data_tab(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        ui.horizontal(|ui| {
            if ui.button(strings.export_profiles).clicked() {
                self.export_profiles();
            }
            if ui.button(strings.import_profiles).clicked() {
                self.pick_profiles_import();
            }
        });
        if ui.button(strings.view_log).clicked() {
            self.open_log();
        }
        if let Some(notice) = &self.settings_notice {
            ui.label(RichText::new(notice).small().color(theme::MUTED));
        }
    }

    fn night_tab(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        let mut night = self.state.config.night.clone();
        ui.checkbox(&mut night.enabled, strings.night_enable);
        ui.add_enabled_ui(night.enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label(strings.night_start);
                time_input(ui, &mut night.start);
                ui.label(strings.night_end);
                time_input(ui, &mut night.end);
            });
            kelvin_input(ui, strings.night_kelvin, &mut night.kelvin);
            ui.horizontal(|ui| {
                ui.checkbox(&mut night.bedtime_enabled, strings.bedtime);
                ui.add_enabled_ui(night.bedtime_enabled, |ui| {
                    time_input(ui, &mut night.bedtime_start);
                });
            });
            if night.bedtime_enabled {
                kelvin_input(ui, strings.bedtime, &mut night.bedtime_kelvin);
            }
            ui.label(
                RichText::new(strings.night_limit_hint)
                    .small()
                    .color(theme::MUTED),
            );
            ui.checkbox(&mut night.fast_transition, strings.fast_transition);
            ui.checkbox(&mut night.pause_in_games, strings.pause_in_games);
            ui.label(
                RichText::new(format!(
                    "{}: {} K",
                    strings.night_now, self.state.night_kelvin
                ))
                .small()
                .color(theme::MUTED),
            );
        });
        if night != self.state.config.night {
            self.state.config.night = night.clone();
            self.send(Command::SetNight(night));
        }
    }

    fn hotkey_row(&mut self, ui: &mut egui::Ui, slot: HotkeySlot, label: &str) {
        let strings = self.strings;
        let value = self.hotkey_mut(slot).clone();
        let has_value = !value.is_empty();
        let display = if self.capturing_hotkey == Some(slot) {
            strings.press_keys.to_string()
        } else if has_value {
            value
        } else {
            strings.no_shortcut.to_string()
        };
        ui.horizontal(|ui| {
            ui.label(label);
            let button = egui::Button::new(RichText::new(display).size(12.0))
                .min_size(egui::vec2(110.0, 22.0));
            if ui.add(button).clicked() {
                self.capturing_hotkey = Some(slot);
            }
            if has_value
                && widgets::icon_only_button(
                    ui,
                    Icon::Trash,
                    strings.remove,
                    theme::DANGER,
                    theme::DANGER_HOVER,
                )
            {
                self.capturing_hotkey = None;
                self.set_hotkey(slot, String::new());
            }
        });
    }

    fn hotkey_mut(&mut self, slot: HotkeySlot) -> &mut String {
        match slot {
            HotkeySlot::Toggle => &mut self.state.config.hotkey,
            HotkeySlot::Cycle => &mut self.state.config.cycle_hotkey,
            HotkeySlot::Compare => &mut self.state.config.compare_hotkey,
        }
    }

    fn set_hotkey(&mut self, slot: HotkeySlot, text: String) {
        *self.hotkey_mut(slot) = text;
        self.restart_needed = true;
        self.send(Command::SetHotkeys {
            toggle: self.state.config.hotkey.clone(),
            cycle: self.state.config.cycle_hotkey.clone(),
            compare: self.state.config.compare_hotkey.clone(),
        });
    }

    fn handle_hotkey_capture(&mut self, ctx: &egui::Context) {
        let Some(slot) = self.capturing_hotkey else {
            return;
        };
        let mut action: Option<Option<String>> = None;
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    if *key == egui::Key::Escape {
                        action = Some(None);
                        break;
                    }
                    if let Some(text) = format_hotkey(modifiers, *key) {
                        action = Some(Some(text));
                        break;
                    }
                }
            }
        });
        let Some(action) = action else {
            return;
        };
        self.capturing_hotkey = None;
        if let Some(text) = action {
            self.set_hotkey(slot, text);
        }
    }

    pub(super) fn process_window(&mut self, ctx: &egui::Context) {
        if !self.show_processes {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        let mut add: Option<String> = None;
        egui::Window::new(strings.select_process)
            .open(&mut open)
            .default_size([560.0, 300.0])
            .max_width(560.0)
            .max_height(320.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(strings.filter);
                    ui.text_edit_singleline(&mut self.process_filter);
                    if ui.button(strings.refresh).clicked() {
                        self.refresh_processes();
                    }
                });
                ui.separator();
                ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
                egui::ScrollArea::both()
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        let filter = self.process_filter.to_lowercase();
                        for process in &self.process_list {
                            if !process.search.contains(&filter) {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                if ui.button(strings.add).clicked() {
                                    add = Some(process.path.clone());
                                }
                                match &process.title {
                                    Some(title) => {
                                        ui.label(RichText::new(&process.name).strong());
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(title).small().color(theme::MUTED),
                                            )
                                            .extend(),
                                        );
                                    }
                                    None => {
                                        ui.label(&process.name);
                                    }
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&process.path).small().color(theme::MUTED),
                                    )
                                    .extend(),
                                );
                            });
                        }
                    });
            });
        self.show_processes = open;
        if let Some(path) = add {
            self.add_profile(path);
            self.show_processes = false;
        }
    }

    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(index) = self.confirm_remove else {
            return;
        };
        let strings = self.strings;
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let profile_name = self
            .state
            .config
            .profiles
            .get(index)
            .map(|profile| profile.name.as_str())
            .unwrap_or_default();
        egui::Window::new(strings.remove)
            .open(&mut open)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.label(strings.remove_question);
                if !profile_name.is_empty() {
                    ui.label(RichText::new(profile_name).strong());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let remove =
                        egui::Button::new(RichText::new(strings.remove).color(Color32::WHITE))
                            .fill(theme::DANGER);
                    confirm = ui.add(remove).clicked();
                    cancel = ui.button(strings.cancel).clicked();
                });
            });
        if confirm {
            self.confirm_remove = None;
            self.send(Command::RemoveProfile(index));
            self.selection = Selection::Desktop;
        } else if cancel || !open {
            self.confirm_remove = None;
        }
    }

    pub(super) fn open_log(&mut self) {
        self.log_text = self.log_report();
        self.show_log = true;
    }

    fn log_report(&self) -> String {
        let strings = self.strings;
        let mut warnings: Vec<&str> = self.state.warnings.iter().map(String::as_str).collect();
        warnings.extend(self.init_error.as_deref());
        warnings.extend(self.local_warning.as_deref());
        let warnings = if warnings.is_empty() {
            strings.no_warnings.to_string()
        } else {
            warnings.join("\n")
        };
        format!(
            "== {} ==\n{warnings}\n\n== {} ==\n{}\n\n== {} ==\n{}",
            strings.warnings,
            strings.diagnostics,
            self.diagnostics.trim_end(),
            strings.recent_log,
            logging::tail(200)
        )
    }

    pub(super) fn log_window(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        egui::Window::new(strings.log_title)
            .open(&mut open)
            .default_size([560.0, 300.0])
            .max_height(320.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(strings.copy).clicked() {
                        ui.ctx().copy_text(self.log_text.clone());
                    }
                    if ui.button(strings.refresh).clicked() {
                        self.log_text = self.log_report();
                    }
                });
                ui.separator();
                egui::ScrollArea::both()
                    .max_height(260.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&self.log_text).monospace().size(11.0))
                                .selectable(true),
                        );
                    });
            });
        self.show_log = open;
    }

    pub(super) fn transfer_window(&mut self, ctx: &egui::Context) {
        let Some(file) = &self.pending_transfer else {
            return;
        };
        let strings = self.strings;
        let mut open = true;
        let mut choice: Option<bool> = None;
        let mut cancel = false;
        egui::Window::new(strings.import_profiles)
            .open(&mut open)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.label(format!(
                    "{}: {}",
                    strings.import_profiles_desc,
                    file.profiles.len()
                ));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(strings.merge_hint)
                        .small()
                        .color(theme::MUTED),
                );
                ui.label(
                    RichText::new(strings.replace_hint)
                        .small()
                        .color(theme::MUTED),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(strings.merge).clicked() {
                        choice = Some(false);
                    }
                    let replace =
                        egui::Button::new(RichText::new(strings.replace).color(Color32::WHITE))
                            .fill(theme::DANGER);
                    if ui.add(replace).clicked() {
                        choice = Some(true);
                    }
                    cancel = ui.button(strings.cancel).clicked();
                });
            });
        if let Some(replace) = choice {
            if let Some(file) = self.pending_transfer.take() {
                let config = if replace {
                    crate::transfer::replace(&self.state.config, &file)
                } else {
                    crate::transfer::merge(&self.state.config, &file)
                };
                self.replace_config(config);
                self.selection = Selection::Desktop;
            }
        } else if cancel || !open {
            self.pending_transfer = None;
        }
    }
}

fn gpu_label(strings: &i18n::Strings, gpu: GpuChoice) -> &'static str {
    match gpu {
        GpuChoice::Auto => strings.auto,
        GpuChoice::Amd => "AMD",
        GpuChoice::Nvidia => "NVIDIA",
        GpuChoice::Generic => strings.gpu_generic,
    }
}

fn time_input(ui: &mut egui::Ui, minutes: &mut u16) {
    let mut hour = *minutes / 60;
    let mut minute = *minutes % 60;
    let hour_changed = ui
        .add(
            egui::DragValue::new(&mut hour)
                .range(0..=23)
                .custom_formatter(|v, _| format!("{v:02}")),
        )
        .changed();
    ui.label(":");
    let minute_changed = ui
        .add(
            egui::DragValue::new(&mut minute)
                .range(0..=59)
                .speed(0.5)
                .custom_formatter(|v, _| format!("{v:02}")),
        )
        .changed();
    if hour_changed || minute_changed {
        *minutes = hour * 60 + minute;
    }
}

fn kelvin_input(ui: &mut egui::Ui, label: &str, kelvin: &mut u32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::Slider::new(kelvin, 1900..=6500)
                .step_by(100.0)
                .suffix(" K"),
        );
    });
}

fn format_hotkey(modifiers: &egui::Modifiers, key: egui::Key) -> Option<String> {
    let name = key.name();
    let is_function_key = name
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    let allowed = (name.len() == 1 && name.chars().all(|ch| ch.is_ascii_alphanumeric()))
        || is_function_key
        || name == "Space";
    if !allowed {
        return None;
    }

    let mut parts = Vec::new();
    if modifiers.ctrl || modifiers.command {
        parts.push("Ctrl");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    if parts.is_empty() && !is_function_key {
        return None;
    }
    parts.push(name);
    Some(parts.join("+"))
}
