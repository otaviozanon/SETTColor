use crate::autostart;
use crate::i18n::{self, Strings};
use crate::icons;
use crate::logging;
use crate::processes::{self, ProcessEntry};
use crate::theme;
use crate::tray::{self, Tray};
use crate::widgets::{self, Icon};
use eframe::egui;
use egui::{Color32, RichText};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use settcolor_core::config::{Config, Language, Profile};
use settcolor_core::import;
use settcolor_core::model::{ALL_ATTRS, Attr, Display, DisplayMode};
use settcolor_core::resolution::Win32Resolution;
use settcolor_core::worker::{AppState, Command, ProfileRef};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};

pub struct CoreHandle {
    pub tx: Sender<Command>,
    pub rx: Receiver<AppState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Desktop,
    Profile(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HotkeySlot {
    Toggle,
    Cycle,
}

pub struct ImportPreview {
    pub config: Config,
    pub notice: String,
}

pub struct App {
    pub core: Option<CoreHandle>,
    pub state: AppState,
    pub strings: &'static Strings,
    pub selection: Selection,
    pub hidden: bool,
    pub start_hidden: bool,
    pub first_frame: bool,
    pub quit_requested: bool,
    pub init_error: Option<String>,
    pub diagnostics: String,
    pub gpu_label: String,
    pub show_settings: bool,
    pub show_processes: bool,
    pub process_list: Vec<ProcessEntry>,
    pub process_filter: String,
    pub pending_import: Option<ImportPreview>,
    pub import_checked: bool,
    pub confirm_remove: Option<usize>,
    pub selected_monitor: usize,
    pub tray: Option<Tray>,
    pub tray_events: Receiver<tray_icon::menu::MenuEvent>,
    pub tray_clicks: Receiver<tray_icon::TrayIconEvent>,
    pub modes: HashMap<String, Vec<DisplayMode>>,
    pub icons: HashMap<String, Option<egui::TextureHandle>>,
    pub local_warning: Option<String>,
    pub capturing_hotkey: Option<HotkeySlot>,
    pub hotkeys_changed: bool,
    pub hwnd: isize,
    pub window_pos: Option<(i32, i32)>,
    pub window_style: Option<isize>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        core: Option<CoreHandle>,
        config: Config,
        start_hidden: bool,
        init_error: Option<String>,
        diagnostics: String,
        gpu_label: String,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        cc.egui_ctx.set_pixels_per_point(1.0);

        let language = i18n::resolve_language(config.language);
        let strings = i18n::resolve(language);
        let tray = tray::create(strings);
        let (tray_tx, tray_events) = std::sync::mpsc::channel();
        tray_icon::menu::MenuEvent::set_event_handler(Some(move |event| {
            let _ = tray_tx.send(event);
        }));
        let (click_tx, tray_clicks) = std::sync::mpsc::channel();
        tray_icon::TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = click_tx.send(event);
        }));

        let state = AppState {
            displays: Vec::new(),
            active_profile: None,
            active_index: None,
            boost: true,
            hotkey_ok: true,
            config,
            warnings: Vec::new(),
        };

        Self {
            core,
            state,
            strings,
            selection: Selection::Desktop,
            hidden: false,
            start_hidden,
            first_frame: true,
            quit_requested: false,
            init_error,
            diagnostics,
            gpu_label,
            show_settings: false,
            show_processes: false,
            process_list: Vec::new(),
            process_filter: String::new(),
            pending_import: None,
            import_checked: false,
            confirm_remove: None,
            selected_monitor: 0,
            tray,
            tray_events,
            tray_clicks,
            modes: HashMap::new(),
            icons: HashMap::new(),
            local_warning: None,
            capturing_hotkey: None,
            hotkeys_changed: false,
            hwnd: 0,
            window_pos: None,
            window_style: None,
        }
    }

    fn send(&self, command: Command) {
        if let Some(core) = &self.core {
            let _ = core.tx.send(command);
        }
    }

    fn poll_state(&mut self) {
        let Some(core) = &self.core else { return };
        let mut changed = false;
        while let Ok(state) = core.rx.try_recv() {
            self.strings = i18n::resolve(i18n::resolve_language(state.config.language));
            self.state = state;
            changed = true;
        }
        if changed {
            if self.selected_monitor >= self.state.displays.len() {
                self.selected_monitor = 0;
            }
            if let Some(tray) = &self.tray {
                let _ = tray._icon.set_tooltip(Some(self.tooltip()));
                tray.boost.set_text(if self.state.boost {
                    self.strings.tray_boost_on
                } else {
                    self.strings.tray_boost_off
                });
            }
        }
    }

    fn tooltip(&self) -> String {
        match &self.state.active_profile {
            Some(name) => format!("SETTColor — {}", name),
            None => "SETTColor".to_string(),
        }
    }

    fn hide_window(&mut self) {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW,
            WS_EX_TOOLWINDOW,
        };
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(self.hwnd as *mut _);
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                self.window_pos = Some((rect.left, rect.top));
            }
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            self.window_style = Some(current);
            let style = (current | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            let _ = SetWindowPos(
                hwnd,
                None,
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
            SetWindowLongPtrW, SetWindowPos, ShowWindow,
        };
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(self.hwnd as *mut _);
            let (x, y) = self.window_pos.unwrap_or((100, 100));
            if let Some(style) = self.window_style.take() {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            }
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        self.hidden = false;
        ctx.request_repaint();
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else { return };
        let show_id = tray.show.id().clone();
        let boost_id = tray.boost.id().clone();
        let quit_id = tray.quit.id().clone();
        while let Ok(event) = self.tray_events.try_recv() {
            if event.id == show_id {
                self.show_window(ctx);
            } else if event.id == boost_id {
                self.send(Command::ToggleBoost);
            } else if event.id == quit_id {
                self.request_quit(ctx);
            }
        }

        while let Ok(event) = self.tray_clicks.try_recv() {
            match event {
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
                | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                } => self.show_window(ctx),
                _ => {}
            }
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window();
            self.hidden = true;
        }
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        if self.quit_requested {
            return;
        }
        self.quit_requested = true;
        self.send(Command::Shutdown);
        std::thread::sleep(std::time::Duration::from_millis(250));
        if self.hwnd != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(windows::Win32::Foundation::HWND(self.hwnd as *mut _)),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn restart_app(&mut self, ctx: &egui::Context) {
        use std::os::windows::process::CommandExt;

        let Ok(exe) = std::env::current_exe() else {
            self.local_warning = Some("Não foi possível localizar o executável.".into());
            return;
        };
        let command = format!(
            "ping 127.0.0.1 -n 3 >nul & start \"\" \"{}\"",
            exe.display()
        );
        let spawned = std::process::Command::new("cmd")
            .arg("/C")
            .arg(command)
            .creation_flags(0x08000000)
            .spawn();
        match spawned {
            Ok(_) => {
                self.send(Command::Shutdown);
                std::thread::sleep(std::time::Duration::from_millis(300));
                self.quit_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.local_warning = Some(format!("Reiniciar: {e}"));
                logging::log(&format!("restart: {e}"));
            }
        }
    }

    fn add_profile(&mut self, path: String) {
        let name = processes::exe_stem(&path);
        let exe = name.to_lowercase();
        let profile = Profile {
            name,
            path,
            exe,
            colors: self.state.config.desktop.colors.clone(),
            resolution: None,
        };
        self.send(Command::UpsertProfile(profile));
    }

    fn pick_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Executáveis", &["exe"])
            .pick_file()
        {
            self.add_profile(path.display().to_string());
        }
    }

    fn mode_cache(&mut self, device: &str) -> Vec<DisplayMode> {
        self.modes
            .entry(device.to_string())
            .or_insert_with(|| Win32Resolution::list_modes(device).unwrap_or_default())
            .clone()
    }

    fn icon_for(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if !self.icons.contains_key(path) {
            let texture = icons::load_icon(path)
                .map(|image| ctx.load_texture(path, image, egui::TextureOptions::LINEAR));
            self.icons.insert(path.to_string(), texture);
        }
        self.icons.get(path).cloned().flatten()
    }

    fn refresh_processes(&mut self) {
        self.process_list = processes::running_processes();
        if let Some(me) = std::env::current_exe().ok() {
            let me = me.display().to_string();
            self.process_list
                .retain(|p| !p.path.eq_ignore_ascii_case(&me));
        }
    }

    fn preview_import(&mut self) {
        let dir = settcolor_core::config::old_config_dir();
        let ini_path = dir.join("vibranceGUI.ini");
        let xml_path = dir.join("applicationData.xml");
        let ini = std::fs::read_to_string(&ini_path)
            .ok()
            .and_then(|t| import::parse_ini(&t).ok());
        let apps = std::fs::read_to_string(&xml_path)
            .ok()
            .and_then(|t| import::parse_application_xml(&t).ok());
        let (Some(ini), Some(apps)) = (ini, apps) else {
            self.local_warning = Some("Config antiga não encontrada.".into());
            return;
        };
        let displays: Vec<_> = self
            .state
            .displays
            .iter()
            .map(|d| d.display.clone())
            .collect();
        match import::build_import(&ini, &apps, &displays) {
            Ok(result) => {
                let mut config = result.config;
                config.language = self.state.config.language;
                config.autostart = self.state.config.autostart;
                config.gpu = self.state.config.gpu;
                config.hotkey = self.state.config.hotkey.clone();
                self.pending_import = Some(ImportPreview {
                    notice: result.notice,
                    config,
                });
            }
            Err(e) => self.local_warning = Some(e),
        }
    }

    fn maybe_offer_import(&mut self) {
        if self.import_checked
            || !self.state.config.profiles.is_empty()
            || self.state.displays.is_empty()
        {
            return;
        }
        self.import_checked = true;
        let marker = settcolor_core::config::config_path().with_file_name("imported");
        if marker.exists() {
            return;
        }
        let dir = settcolor_core::config::old_config_dir();
        if dir.join("vibranceGUI.ini").exists() && dir.join("applicationData.xml").exists() {
            self.preview_import();
        }
    }

    fn mark_imported(&self) {
        let marker = settcolor_core::config::config_path().with_file_name("imported");
        let _ = std::fs::write(marker, b"1");
    }

    fn set_local_color(&mut self, target: ProfileRef, device: &str, attr: Attr, value: i32) {
        match target {
            ProfileRef::Desktop => {
                self.state
                    .config
                    .desktop
                    .colors
                    .entry(device.to_string())
                    .or_default()
                    .insert(attr, value);
            }
            ProfileRef::Index(index) => {
                if let Some(profile) = self.state.config.profiles.get_mut(index) {
                    profile
                        .colors
                        .entry(device.to_string())
                        .or_default()
                        .insert(attr, value);
                }
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let strings = self.strings;
        egui::SidePanel::left("sidebar")
            .exact_width(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin {
                    left: 8,
                    right: 20,
                    top: 8,
                    bottom: 8,
                }),
            )
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(RichText::new("SETT").font(theme::semibold(20.0)));
                    ui.label(
                        RichText::new("Color")
                            .font(theme::semibold(20.0))
                            .color(theme::GOLD),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(2.0);
                        let boost_text = if self.state.boost {
                            strings.boost_on
                        } else {
                            strings.boost_off
                        };
                        let fill = if self.state.boost {
                            Color32::from_rgb(22, 101, 52)
                        } else {
                            Color32::from_rgb(87, 35, 35)
                        };
                        let response = ui.add_sized(
                            [44.0, 20.0],
                            egui::Button::new(
                                RichText::new(boost_text).size(11.0).color(Color32::WHITE),
                            )
                            .fill(fill),
                        );
                        if response.on_hover_text(strings.boost_hint).clicked() {
                            self.send(Command::ToggleBoost);
                        }
                    });
                });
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
                let list_height = (ui.available_height() - 82.0).max(80.0);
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
                        let profiles: Vec<(usize, String, String, bool)> = self
                            .state
                            .config
                            .profiles
                            .iter()
                            .enumerate()
                            .map(|(index, profile)| {
                                (
                                    index,
                                    profile.name.clone(),
                                    profile.path.clone(),
                                    !Path::new(&profile.path).exists(),
                                )
                            })
                            .collect();
                        for (index, name, path, missing) in profiles {
                            let icon = self.icon_for(ui.ctx(), &path);
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.horizontal(|ui| {
                                    if let Some(texture) = icon {
                                        ui.add(
                                            egui::Image::new(&texture)
                                                .fit_to_exact_size(egui::vec2(16.0, 16.0)),
                                        );
                                    } else if missing {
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
                                    let width = (ui.available_width() - 24.0).max(40.0);
                                    let label = ui.add_sized(
                                        [width, 18.0],
                                        egui::SelectableLabel::new(
                                            selected,
                                            RichText::new(name.to_uppercase()).size(12.0),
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
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    if widgets::icon_button(ui, Icon::Settings, strings.settings) {
                        self.show_settings = true;
                    }
                    if widgets::icon_button(ui, Icon::List, strings.processes) {
                        self.refresh_processes();
                        self.show_processes = true;
                    }
                    if widgets::icon_button(ui, Icon::Plus, strings.add_app) {
                        self.pick_file();
                    }
                    ui.separator();
                    if !self.state.warnings.is_empty() || self.local_warning.is_some() {
                        let count =
                            self.state.warnings.len() + usize::from(self.local_warning.is_some());
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 20.0),
                            egui::Sense::hover(),
                        );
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
                            format!("{} ({})", strings.warnings, count),
                            egui::FontId::proportional(11.0),
                            theme::GOLD,
                        );
                    }
                });
                let rect = ui.max_rect();
                ui.painter().vline(
                    rect.right() + 13.5,
                    ui.clip_rect().y_range(),
                    egui::Stroke::new(1.0_f32, Color32::BLACK),
                );
            });
    }

    fn detail(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(error) = &self.init_error {
                ui.add_space(20.0);
                ui.heading(self.strings.no_gpu);
                ui.add_space(8.0);
                ui.label(error);
                ui.add_space(12.0);
                if ui.button(self.strings.copy_diagnostics).clicked() {
                    ui.ctx().copy_text(self.diagnostics.clone());
                }
                return;
            }
            if !self.state.hotkey_ok {
                ui.label(RichText::new(self.strings.hotkey_failed).color(theme::GOLD));
            }
            if self
                .state
                .displays
                .iter()
                .any(|display| display.display.primary)
            {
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
                Selection::Profile(index) => {
                    if index < self.state.config.profiles.len() {
                        self.editor(ui, ProfileRef::Index(index));
                    } else {
                        self.selection = Selection::Desktop;
                    }
                }
            }
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui, target: ProfileRef) {
        let strings = self.strings;
        let (name, path) = match target {
            ProfileRef::Desktop => (strings.desktop.to_string(), String::new()),
            ProfileRef::Index(index) => {
                let profile = &self.state.config.profiles[index];
                (profile.name.clone(), profile.path.clone())
            }
        };

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading(&name);
        });
        let hint = match target {
            ProfileRef::Desktop => strings.desktop_hint.to_string(),
            ProfileRef::Index(_) => strings.profile_hint.replace("{}", &name),
        };
        ui.label(RichText::new(hint).small().color(Color32::GRAY));
        if let ProfileRef::Index(index) = target {
            let missing = !Path::new(&path).exists();
            ui.horizontal(|ui| {
                if missing {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    widgets::paint_icon(ui.painter(), rect, Icon::Warning, theme::GOLD);
                }
                ui.label(RichText::new(path.clone()).small().color(if missing {
                    theme::GOLD
                } else {
                    Color32::GRAY
                }));
            });
            let mut new_name = self.state.config.profiles[index].name.clone();
            ui.horizontal(|ui| {
                ui.label(strings.name);
                if ui.text_edit_singleline(&mut new_name).changed() {
                    self.state.config.profiles[index].name = new_name.clone();
                    let mut profile = self.state.config.profiles[index].clone();
                    profile.name = new_name;
                    self.send(Command::UpsertProfile(profile));
                }
            });
        }
        ui.add_space(8.0);

        let displays = self.state.displays.clone();
        if displays.is_empty() {
            ui.label(strings.loading);
            return;
        }

        let mut order: Vec<usize> = (0..displays.len()).collect();
        order.sort_by_key(|&index| !displays[index].display.primary);
        let mut selected = self.selected_monitor.min(displays.len() - 1);
        let selected_label = monitor_label(strings, selected, &displays[selected].display);
        egui::ComboBox::from_id_salt("monitor_select")
            .width(200.0)
            .selected_text(RichText::new(selected_label).size(12.0))
            .show_ui(ui, |ui| {
                for &index in &order {
                    let label = monitor_label(strings, index, &displays[index].display);
                    if ui.selectable_label(selected == index, label).clicked() {
                        selected = index;
                    }
                }
            });
        self.selected_monitor = selected;
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);

        let display_state = displays[selected].clone();
        let display = &display_state.display;
        let device = display.device.clone();
        let current = display_state.current.clone();
        let modes = self.mode_cache(&device);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(4.0);
                for attr in ALL_ATTRS {
                    let Some(range) = display.caps.range(attr) else {
                        continue;
                    };
                    let fallback = match target {
                        ProfileRef::Desktop => self
                            .state
                            .config
                            .desktop
                            .colors
                            .get(&device)
                            .and_then(|values| values.get(&attr))
                            .copied()
                            .or_else(|| current.get(&attr).copied())
                            .unwrap_or(range.default),
                        ProfileRef::Index(index) => self
                            .state
                            .config
                            .profiles
                            .get(index)
                            .and_then(|p| p.colors.get(&device))
                            .and_then(|v| v.get(&attr))
                            .copied()
                            .or_else(|| {
                                self.state
                                    .config
                                    .desktop
                                    .colors
                                    .get(&device)
                                    .and_then(|v| v.get(&attr))
                                    .copied()
                            })
                            .or_else(|| current.get(&attr).copied())
                            .unwrap_or(range.default),
                    };
                    let mut value = fallback;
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
                                    RichText::new(format!(
                                        "{}%",
                                        settcolor_core::model::percent(value, &range)
                                    ))
                                    .small()
                                    .color(Color32::GRAY),
                                );
                            },
                        );

                        let gap = (ui.available_width() - 54.0).max(0.0);
                        ui.add_space(gap);
                        let default_button =
                            egui::Button::new(RichText::new(strings.default_value).size(11.0));
                        if ui.add_sized([50.0, 18.0], default_button).clicked() {
                            changed_value = Some(range.default);
                        }
                    });
                    if let Some(new_value) = changed_value {
                        self.set_local_color(target, &device, attr, new_value);
                        self.send(Command::SetColor {
                            profile: match target {
                                ProfileRef::Desktop => ProfileRef::Desktop,
                                ProfileRef::Index(index) => ProfileRef::Index(index),
                            },
                            device: device.clone(),
                            attr,
                            value: new_value,
                        });
                    }
                }

                if let ProfileRef::Index(index) = target {
                    ui.add_space(8.0);
                    ui.separator();
                    let mut enabled = self.state.config.profiles[index].resolution.is_some();
                    if ui
                        .checkbox(&mut enabled, strings.resolution_switch)
                        .changed()
                    {
                        let resolution = if enabled {
                            Win32Resolution::current_mode(&device).ok()
                        } else {
                            None
                        };
                        self.state.config.profiles[index].resolution = resolution;
                        let profile = self.state.config.profiles[index].clone();
                        self.send(Command::UpsertProfile(profile));
                    }
                    if enabled {
                        if let Some(current_mode) = self.state.config.profiles[index].resolution {
                            let mut selected_mode = current_mode;
                            egui::ComboBox::from_id_salt("resolution")
                                .selected_text(format!(
                                    "{}x{} @ {} Hz",
                                    selected_mode.width,
                                    selected_mode.height,
                                    selected_mode.refresh
                                ))
                                .show_ui(ui, |ui| {
                                    for mode in &modes {
                                        let label = format!(
                                            "{}x{} @ {} Hz",
                                            mode.width, mode.height, mode.refresh
                                        );
                                        if ui
                                            .selectable_label(*mode == selected_mode, label)
                                            .clicked()
                                        {
                                            selected_mode = *mode;
                                        }
                                    }
                                });
                            if selected_mode != current_mode {
                                self.state.config.profiles[index].resolution = Some(selected_mode);
                                let profile = self.state.config.profiles[index].clone();
                                self.send(Command::UpsertProfile(profile));
                            }
                        }
                    }
                }

                if !self.state.warnings.is_empty() {
                    ui.add_space(10.0);
                    ui.separator();
                    for warning in &self.state.warnings {
                        ui.label(RichText::new(format!("(!) {warning}")).color(theme::GOLD));
                    }
                }
            });
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        self.handle_hotkey_capture(ctx);
        let strings = self.strings;
        let mut open = true;
        let mut affect_primary = self.state.config.affect_primary_only;
        let mut never_resolution = self.state.config.never_change_resolution;
        let mut language = self.state.config.language;
        let autostart_enabled = autostart::is_enabled();
        let mut autostart_checked = autostart_enabled;

        egui::Window::new(strings.settings)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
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
                if ui
                    .checkbox(&mut autostart_checked, strings.autostart)
                    .changed()
                {
                    match autostart::set_enabled(autostart_checked) {
                        Ok(()) => self.send(Command::SetAutostart(autostart_checked)),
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
                ui.separator();
                ui.label(RichText::new(strings.shortcuts).strong());
                self.hotkey_row(ui, HotkeySlot::Toggle, strings.hotkey_toggle_label);
                self.hotkey_row(ui, HotkeySlot::Cycle, strings.hotkey_cycle_label);
                if self.hotkeys_changed {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(strings.restart_to_apply)
                                .small()
                                .color(theme::GOLD),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(strings.restart_now).color(Color32::BLACK),
                                )
                                .fill(theme::GOLD),
                            )
                            .clicked()
                        {
                            self.restart_app(ctx);
                        }
                    });
                }
                if let Some(warning) = &self.local_warning {
                    ui.label(RichText::new(format!("(!) {warning}")).color(theme::GOLD));
                }
            });
        self.show_settings = open;
    }

    fn hotkey_row(&mut self, ui: &mut egui::Ui, slot: HotkeySlot, label: &str) {
        let strings = self.strings;
        let value = match slot {
            HotkeySlot::Toggle => self.state.config.hotkey.clone(),
            HotkeySlot::Cycle => self.state.config.cycle_hotkey.clone(),
        };
        ui.horizontal(|ui| {
            ui.label(label);
            let text = if self.capturing_hotkey == Some(slot) {
                strings.press_keys.to_string()
            } else {
                value
            };
            let button =
                egui::Button::new(RichText::new(text).size(12.0)).min_size(egui::vec2(120.0, 22.0));
            if ui.add(button).clicked() {
                self.capturing_hotkey = Some(slot);
            }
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
        let Some(text) = action else {
            return;
        };
        match slot {
            HotkeySlot::Toggle => self.state.config.hotkey = text,
            HotkeySlot::Cycle => self.state.config.cycle_hotkey = text,
        }
        self.hotkeys_changed = true;
        self.send(Command::SetHotkeys {
            toggle: self.state.config.hotkey.clone(),
            cycle: self.state.config.cycle_hotkey.clone(),
        });
    }

    fn process_window(&mut self, ctx: &egui::Context) {
        if !self.show_processes {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        let mut add: Option<String> = None;
        egui::Window::new(strings.select_process)
            .open(&mut open)
            .default_size([480.0, 300.0])
            .max_width(480.0)
            .max_height(320.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(strings.filter);
                    ui.text_edit_singleline(&mut self.process_filter);
                    if ui.button(strings.refresh).clicked() {
                        self.refresh_processes();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let filter = self.process_filter.to_lowercase();
                        for process in &self.process_list {
                            if !filter.is_empty()
                                && !process.name.to_lowercase().contains(&filter)
                                && !process.path.to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                if ui.button(strings.add).clicked() {
                                    add = Some(process.path.clone());
                                }
                                ui.label(&process.name);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&process.path).small().color(Color32::GRAY),
                                    )
                                    .truncate(),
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

    fn import_window(&mut self, ctx: &egui::Context) {
        if self.pending_import.is_none() {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        let mut accept = false;
        let mut cancel = false;
        egui::Window::new(strings.import_title)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                let preview = self.pending_import.as_ref().unwrap();
                ui.label(strings.import_desc);
                ui.add_space(6.0);
                ui.label(&preview.notice);
                ui.label(format!(
                    "{}: {}",
                    strings.profiles,
                    preview.config.profiles.len()
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(strings.import_confirm).clicked() {
                        accept = true;
                    }
                    if ui.button(strings.cancel).clicked() {
                        cancel = true;
                    }
                });
            });
        if accept {
            if let Some(preview) = self.pending_import.take() {
                self.send(Command::ReplaceConfig(Box::new(preview.config)));
                self.mark_imported();
                self.selection = Selection::Desktop;
            }
        } else if cancel || !open {
            self.pending_import = None;
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        if self.confirm_remove.is_none() {
            return;
        }
        let strings = self.strings;
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let profile_name = self
            .confirm_remove
            .and_then(|index| self.state.config.profiles.get(index))
            .map(|profile| profile.name.clone())
            .unwrap_or_default();
        egui::Window::new(strings.remove)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(strings.remove_question);
                if !profile_name.is_empty() {
                    ui.label(RichText::new(&profile_name).strong());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let remove =
                        egui::Button::new(RichText::new(strings.remove).color(Color32::WHITE))
                            .fill(theme::DANGER);
                    if ui.add(remove).clicked() {
                        confirm = true;
                    }
                    if ui.button(strings.cancel).clicked() {
                        cancel = true;
                    }
                });
            });
        if confirm {
            if let Some(index) = self.confirm_remove.take() {
                self.send(Command::RemoveProfile(index));
                self.selection = Selection::Desktop;
            }
        } else if cancel || !open {
            self.confirm_remove = None;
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

fn format_hotkey(modifiers: &egui::Modifiers, key: egui::Key) -> Option<String> {
    let name = key.name();
    let allowed = (name.len() == 1 && name.chars().all(|ch| ch.is_ascii_alphanumeric()))
        || (name.starts_with('F')
            && name[1..]
                .parse::<u8>()
                .map(|n| (1..=12).contains(&n))
                .unwrap_or(false))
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
    let is_function_key = name.starts_with('F') && name[1..].parse::<u8>().is_ok();
    if parts.is_empty() && !is_function_key {
        return None;
    }
    parts.push(name);
    Some(parts.join("+"))
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_state();
        self.poll_tray(ctx);
        self.handle_close(ctx);
        self.maybe_offer_import();

        if self.hwnd == 0 {
            if let Ok(handle) = frame.window_handle() {
                if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                    self.hwnd = win32.hwnd.get() as isize;
                }
            }
        }

        if self.first_frame {
            self.first_frame = false;
            if self.start_hidden {
                self.hide_window();
                self.hidden = true;
            }
        }

        if self.hidden {
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
        }

        self.sidebar(ctx);
        self.detail(ctx);
        self.settings_window(ctx);
        self.process_window(ctx);
        self.import_window(ctx);
        self.confirm_window(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if !self.quit_requested {
            self.send(Command::Shutdown);
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
}
