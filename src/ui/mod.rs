pub mod branding;
mod dialogs;
mod editor;
pub(crate) mod i18n;
mod shell;
mod sidebar;
mod theme;
mod widgets;

use crate::config::{self, Config, Profile};
use crate::logging;
use crate::model::{Attr, DisplayMode};
use crate::transfer;
use crate::win::icons;
use crate::win::processes::{self, ProcessEntry};
use crate::win::resolution::Win32Resolution;
use crate::win::tray::TrayAction;
use crate::worker::{AppState, Command, ProfileRef};
use eframe::egui;
use i18n::Strings;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shell::{Carry, Session, UiEvent};
use std::collections::HashMap;
use std::path::Path;

pub use shell::{CoreHandle, Shell, UiLink};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Desktop,
    Profile(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Shortcuts,
    Data,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeySlot {
    Toggle,
    Cycle,
    Compare,
}

#[derive(Clone)]
struct ProfileIcon {
    texture: Option<egui::TextureHandle>,
    missing: bool,
}

/// One window's worth of UI. Created when the window opens and dropped when it closes;
/// what has to survive in between is borrowed from the [`Shell`].
pub struct App<'a> {
    state: &'a mut AppState,
    session: &'a mut Session,
    strings: &'static Strings,
    selection: Selection,
    init_error: Option<String>,
    diagnostics: String,
    gpu_label: String,
    show_settings: bool,
    settings_tab: SettingsTab,
    show_night: bool,
    show_icons: bool,
    autostart_enabled: bool,
    show_processes: bool,
    process_list: Vec<ProcessEntry>,
    process_filter: String,
    confirm_remove: Option<usize>,
    selected_monitor: usize,
    modes: HashMap<String, Vec<DisplayMode>>,
    icons: HashMap<String, ProfileIcon>,
    local_warning: Option<String>,
    capturing_hotkey: Option<HotkeySlot>,
    restart_needed: bool,
    show_log: bool,
    log_text: String,
    pending_transfer: Option<transfer::ProfilesFile>,
    settings_notice: Option<String>,
    hwnd: isize,
    raise_in: u8,
}

impl<'a> App<'a> {
    fn new(cc: &eframe::CreationContext<'_>, shell: &'a mut Shell) -> Self {
        theme::install(&cc.egui_ctx);
        cc.egui_ctx.set_pixels_per_point(1.0);

        let Shell { state, session } = shell;
        session.attach(cc.egui_ctx.clone());
        let carry = session.carry;
        let selected_monitor = if carry.selected_monitor < state.displays.len() {
            carry.selected_monitor
        } else {
            0
        };

        Self {
            strings: i18n::resolve(i18n::resolve_language(state.config.language)),
            selection: carry.selection,
            init_error: session.init_error.clone(),
            diagnostics: session.diagnostics.clone(),
            gpu_label: session.gpu_label.clone(),
            show_settings: false,
            settings_tab: SettingsTab::General,
            show_night: false,
            show_icons: false,
            autostart_enabled: false,
            show_processes: false,
            process_list: Vec::new(),
            process_filter: String::new(),
            confirm_remove: None,
            selected_monitor,
            modes: HashMap::new(),
            icons: HashMap::new(),
            local_warning: None,
            capturing_hotkey: None,
            restart_needed: carry.restart_needed,
            show_log: false,
            log_text: String::new(),
            pending_transfer: None,
            settings_notice: None,
            hwnd: 0,
            raise_in: if std::mem::take(&mut session.from_tray) {
                2
            } else {
                0
            },
            state,
            session,
        }
    }

    fn send(&self, command: Command) {
        if let Some(core) = &self.session.core {
            let _ = core.tx.send(command);
        }
    }

    fn replace_config(&mut self, config: Config) {
        if self.session.core.is_some() {
            self.send(Command::ReplaceConfig(Box::new(config)));
        } else {
            if let Err(e) = config::save(&config, &config::config_path()) {
                self.local_warning = Some(format!("config: {e}"));
            }
            self.state.config = config;
        }
    }

    fn export_profiles(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(self.strings.json_files, &["json"])
            .set_file_name("settcolor-profiles.json")
            .save_file()
        else {
            return;
        };
        match transfer::export(&self.state.config, &path) {
            Ok(()) => {
                self.settings_notice =
                    Some(format!("{}: {}", self.strings.exported_to, path.display()));
            }
            Err(e) => self.local_warning = Some(format!("{}: {e}", self.strings.export_profiles)),
        }
    }

    fn pick_profiles_import(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(self.strings.json_files, &["json"])
            .pick_file()
        else {
            return;
        };
        match transfer::read(&path) {
            Ok(file) => self.pending_transfer = Some(file),
            Err(e) => self.local_warning = Some(format!("{}: {e}", self.strings.import_profiles)),
        }
    }

    fn set_gpu(&mut self, gpu: config::GpuChoice) {
        self.state.config.gpu = gpu;
        self.restart_needed = true;
        if self.session.core.is_some() {
            self.send(Command::SetGpu(gpu));
        } else if let Err(e) = config::save(&self.state.config, &config::config_path()) {
            self.local_warning = Some(format!("GPU: {e}"));
        }
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok(event) = self.session.events.try_recv() {
            match event {
                UiEvent::State(state) => latest = Some(state),
                UiEvent::Tray(TrayAction::Show) => self.raise_window(),
                UiEvent::Tray(TrayAction::Quit) => self.request_quit(ctx),
                UiEvent::Tray(TrayAction::RestoreIcons(key)) => {
                    self.send(Command::RestoreIconLayout(key));
                }
            }
        }
        let Some(state) = latest else { return };
        self.session.note_status(&state);
        self.strings = i18n::resolve(i18n::resolve_language(state.config.language));
        *self.state = *state;
        if self.selected_monitor >= self.state.displays.len() {
            self.selected_monitor = 0;
        }
    }

    /// Closing sends the app to the tray: the window is destroyed, and its OpenGL
    /// context with it. Keep what the next window needs to pick up where this one left.
    fn handle_close(&mut self, ctx: &egui::Context) {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        self.session.carry = Carry {
            selection: self.selection,
            selected_monitor: self.selected_monitor,
            restart_needed: self.restart_needed,
        };
        if self.hwnd == 0 {
            return;
        }
        let mut rect = RECT::default();
        let read = unsafe { GetWindowRect(HWND(self.hwnd as *mut _), &mut rect) };
        // A minimized window reports -32000 for both coordinates.
        if read.is_ok() && rect.left > -30000 && rect.top > -30000 {
            self.session.window_pos = Some((rect.left, rect.top));
        }
    }

    fn restore_position(&self) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };
        let Some((x, y)) = self.session.window_pos else {
            return;
        };
        unsafe {
            let _ = SetWindowPos(
                HWND(self.hwnd as *mut _),
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn raise_window(&self) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
        };
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(self.hwnd as *mut _);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        if self.session.quit {
            return;
        }
        self.session.quit = true;
        self.session.stop_worker();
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
            "/C ping 127.0.0.1 -n 3 >nul & start \"\" \"{}\"",
            exe.display()
        );
        logging::log(&format!("restart command: {command}"));
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.raw_arg(&command).creation_flags(CREATE_NO_WINDOW);
        match cmd.spawn() {
            Ok(_) => {
                self.session.stop_worker();
                self.session.quit = true;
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

    fn mode_cache(&mut self, device: &str) -> &[DisplayMode] {
        self.modes
            .entry(device.to_string())
            .or_insert_with(|| Win32Resolution::list_modes(device).unwrap_or_default())
    }

    fn icon_for(&mut self, ctx: &egui::Context, path: &str) -> ProfileIcon {
        self.icons
            .entry(path.to_string())
            .or_insert_with(|| ProfileIcon {
                texture: icons::load_icon(path)
                    .map(|image| ctx.load_texture(path, image, egui::TextureOptions::LINEAR)),
                missing: !Path::new(path).exists(),
            })
            .clone()
    }

    fn refresh_processes(&mut self) {
        self.process_list = processes::running_processes();
        if let Ok(me) = std::env::current_exe() {
            let me = me.display().to_string();
            self.process_list
                .retain(|p| !p.path.eq_ignore_ascii_case(&me));
        }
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
}

impl eframe::App for App<'_> {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_events(ctx);
        self.handle_close(ctx);

        if self.hwnd == 0
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            self.hwnd = win32.hwnd.get();
            self.restore_position();
        }

        // eframe only shows the window after the first painted frame, so bringing a
        // window reopened from the tray to the front has to wait for the next one.
        if self.raise_in > 0 && self.hwnd != 0 {
            self.raise_in -= 1;
            if self.raise_in > 0 {
                ctx.request_repaint();
            } else {
                self.raise_window();
            }
        }

        if crate::update::take_installed() {
            self.restart_app(ctx);
            return;
        }
        if matches!(
            crate::update::status(),
            crate::update::Status::Checking | crate::update::Status::Installing
        ) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        self.sidebar(ctx);
        self.detail(ctx);
        self.settings_window(ctx);
        self.night_window(ctx);
        self.icons_window(ctx);
        self.process_window(ctx);
        self.confirm_window(ctx);
        self.log_window(ctx);
        self.transfer_window(ctx);
    }
}
