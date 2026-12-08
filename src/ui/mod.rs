pub mod branding;
mod dialogs;
mod editor;
mod i18n;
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
use crate::win::tray::{self, TrayAction};
use crate::worker::{AppState, Command, ProfileRef};
use eframe::egui;
use i18n::Strings;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct CoreHandle {
    pub tx: Sender<Command>,
    pub rx: Receiver<AppState>,
    pub worker: JoinHandle<()>,
}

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

pub struct App {
    core: Option<CoreHandle>,
    state: AppState,
    strings: &'static Strings,
    selection: Selection,
    hide_on_start: u8,
    quit_requested: bool,
    init_error: Option<String>,
    diagnostics: String,
    gpu_label: String,
    show_settings: bool,
    settings_tab: SettingsTab,
    show_night: bool,
    autostart_enabled: bool,
    show_processes: bool,
    process_list: Vec<ProcessEntry>,
    process_filter: String,
    confirm_remove: Option<usize>,
    selected_monitor: usize,
    tray_events: Receiver<TrayAction>,
    modes: HashMap<String, Vec<DisplayMode>>,
    icons: HashMap<String, ProfileIcon>,
    local_warning: Option<String>,
    capturing_hotkey: Option<HotkeySlot>,
    restart_needed: bool,
    show_log: bool,
    log_text: String,
    pending_transfer: Option<transfer::ProfilesFile>,
    settings_notice: Option<String>,
    last_status: Option<(Option<String>, bool)>,
    hwnd: isize,
    window_pos: Option<(i32, i32)>,
    window_style: Option<isize>,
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
        let (tray_tx, tray_events) = std::sync::mpsc::channel();
        if let Err(e) = tray::spawn(tray_tx, cc.egui_ctx.clone(), strings.show, strings.quit) {
            logging::log(&format!("tray: {e}"));
        }

        Self {
            core,
            state: AppState::empty(config),
            strings,
            selection: Selection::Desktop,
            hide_on_start: if start_hidden { 2 } else { 0 },
            quit_requested: false,
            init_error,
            diagnostics,
            gpu_label,
            show_settings: false,
            settings_tab: SettingsTab::General,
            show_night: false,
            autostart_enabled: false,
            show_processes: false,
            process_list: Vec::new(),
            process_filter: String::new(),
            confirm_remove: None,
            selected_monitor: 0,
            tray_events,
            modes: HashMap::new(),
            icons: HashMap::new(),
            local_warning: None,
            capturing_hotkey: None,
            restart_needed: false,
            show_log: false,
            log_text: String::new(),
            pending_transfer: None,
            settings_notice: None,
            last_status: None,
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

    fn replace_config(&mut self, config: Config) {
        if self.core.is_some() {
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
        if self.core.is_some() {
            self.send(Command::SetGpu(gpu));
        } else if let Err(e) = config::save(&self.state.config, &config::config_path()) {
            self.local_warning = Some(format!("GPU: {e}"));
        }
    }

    fn poll_state(&mut self) {
        let Some(core) = &self.core else { return };
        let Some(state) = core.rx.try_iter().last() else {
            return;
        };
        self.strings = i18n::resolve(i18n::resolve_language(state.config.language));
        self.state = state;
        if self.selected_monitor >= self.state.displays.len() {
            self.selected_monitor = 0;
        }
        self.notify_status_change();
    }

    fn notify_status_change(&mut self) {
        let status = (self.state.active_profile.clone(), self.state.boost);
        let Some(previous) = self.last_status.replace(status.clone()) else {
            return;
        };
        if !self.state.config.notifications || previous == status {
            return;
        }
        let strings = self.strings;
        let text = match status {
            (_, false) => strings.notify_profiles_off.to_string(),
            (Some(name), true) if !previous.1 || previous.0.as_ref() != Some(&name) => {
                format!("{}: {name}", strings.notify_profile)
            }
            (None, true) if !previous.1 => strings.notify_profiles_on.to_string(),
            _ => return,
        };
        tray::notify("SETTColor", &text);
    }

    fn stop_worker(&mut self) {
        let Some(core) = self.core.take() else { return };
        let _ = core.tx.send(Command::Shutdown);
        let deadline = Instant::now() + WORKER_SHUTDOWN_TIMEOUT;
        while !core.worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !core.worker.is_finished() {
            logging::log("worker did not finish before shutdown timeout");
        }
    }

    fn hide_window(&mut self) {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, SW_HIDE, SW_SHOWNOACTIVATE,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
            SetWindowPos, ShowWindow, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(self.hwnd as *mut _);
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() && rect.left > -30000 && rect.top > -30000 {
                self.window_pos = Some((rect.left, rect.top));
            }
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if current & WS_EX_TOOLWINDOW.0 as isize == 0 {
                self.window_style = Some(current);
            }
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
            // The taskbar only drops the button on a fresh show. Keep the window
            // visible off-screen so egui keeps receiving repaints and tray events.
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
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
        ctx.request_repaint();
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        while let Ok(action) = self.tray_events.try_recv() {
            match action {
                TrayAction::Show => self.show_window(ctx),
                TrayAction::Quit => self.request_quit(ctx),
            }
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window();
        }
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        if self.quit_requested {
            return;
        }
        self.quit_requested = true;
        self.stop_worker();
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
                self.stop_worker();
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

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_state();
        self.poll_tray(ctx);
        self.handle_close(ctx);

        if self.hwnd == 0
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            self.hwnd = win32.hwnd.get();
        }

        // eframe re-shows the window right after the first painted frame, so hide again
        // on the next one. Hiding on both frames keeps that show off-screen.
        if self.hide_on_start > 0 && self.hwnd != 0 {
            self.hide_on_start -= 1;
            self.hide_window();
            if self.hide_on_start > 0 {
                ctx.request_repaint();
            }
        }

        self.sidebar(ctx);
        self.detail(ctx);
        self.settings_window(ctx);
        self.night_window(ctx);
        self.process_window(ctx);
        self.confirm_window(ctx);
        self.log_window(ctx);
        self.transfer_window(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_worker();
    }
}
