//! What outlives the window. Closing to the tray destroys the egui window together with
//! its OpenGL context, so everything that has to keep running lives here, not in `App`.

use super::{App, Selection, branding, i18n};
use crate::config::Config;
use crate::logging;
use crate::win::tray::{self, TrayAction};
use crate::worker::{AppState, Command};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    TranslateMessage, WM_APP,
};

const APP_TITLE: &str = "SETTColor";
const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const WM_WAKE: u32 = WM_APP + 2;

pub struct CoreHandle {
    pub tx: Sender<Command>,
    pub worker: JoinHandle<()>,
}

pub(super) enum UiEvent {
    State(Box<AppState>),
    Tray(TrayAction),
}

/// Wakes whichever loop owns the UI thread: egui's while a window exists, the tray
/// wait otherwise.
#[derive(Clone)]
struct Waker {
    ctx: Arc<Mutex<Option<egui::Context>>>,
    thread: u32,
}

impl Waker {
    fn attach(&self, ctx: Option<egui::Context>) {
        *self.ctx.lock().unwrap_or_else(PoisonError::into_inner) = ctx;
    }

    fn wake(&self) {
        match &*self.ctx.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(ctx) => ctx.request_repaint(),
            None => unsafe {
                let _ = PostThreadMessageW(self.thread, WM_WAKE, WPARAM(0), LPARAM(0));
            },
        }
    }
}

/// How the worker and tray threads reach the UI thread.
#[derive(Clone)]
pub struct UiLink {
    tx: Sender<UiEvent>,
    waker: Waker,
}

impl UiLink {
    pub fn state(&self, state: AppState) {
        tray::set_icon_layouts(state.config.icon_layouts.keys().cloned().collect());
        self.send(UiEvent::State(Box::new(state)));
    }

    fn send(&self, event: UiEvent) {
        let _ = self.tx.send(event);
        self.waker.wake();
    }
}

/// View state a reopened window picks up where the previous one left it.
#[derive(Clone, Copy)]
pub(super) struct Carry {
    pub selection: Selection,
    pub selected_monitor: usize,
    pub restart_needed: bool,
}

pub(super) struct Session {
    pub core: Option<CoreHandle>,
    pub events: Receiver<UiEvent>,
    pub init_error: Option<String>,
    pub diagnostics: String,
    pub gpu_label: String,
    pub carry: Carry,
    pub window_pos: Option<(i32, i32)>,
    pub from_tray: bool,
    pub quit: bool,
    waker: Waker,
    last_status: Option<(Option<String>, bool)>,
}

impl Session {
    pub fn attach(&self, ctx: egui::Context) {
        self.waker.attach(Some(ctx));
    }

    /// Shows the tray notice when the active profile or the boost switch changes.
    pub fn note_status(&mut self, state: &AppState) {
        let status = (state.active_profile.clone(), state.boost);
        let Some(previous) = self.last_status.replace(status.clone()) else {
            return;
        };
        if !state.config.notifications || previous == status {
            return;
        }
        let strings = i18n::resolve(i18n::resolve_language(state.config.language));
        let text = match status {
            (_, false) => strings.notify_profiles_off.to_string(),
            (Some(name), true) if !previous.1 || previous.0.as_ref() != Some(&name) => {
                format!("{}: {name}", strings.notify_profile)
            }
            (None, true) if !previous.1 => strings.notify_profiles_on.to_string(),
            _ => return,
        };
        tray::notify(APP_TITLE, &text);
    }

    pub fn stop_worker(&mut self) {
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
}

pub struct Shell {
    pub(super) state: AppState,
    pub(super) session: Session,
}

impl Shell {
    /// Must run on the thread that will own the window: wake-ups are posted to it.
    pub fn new(
        config: Config,
        init_error: Option<String>,
        diagnostics: String,
        gpu_label: String,
    ) -> (Self, UiLink) {
        let waker = Waker {
            ctx: Arc::default(),
            thread: unsafe { GetCurrentThreadId() },
        };
        // PostThreadMessageW fails until the thread has a message queue; peeking creates it.
        unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        let (tx, events) = mpsc::channel();
        let link = UiLink {
            tx,
            waker: waker.clone(),
        };

        let strings = i18n::resolve(i18n::resolve_language(config.language));
        tray::set_icon_layouts(config.icon_layouts.keys().cloned().collect());
        let tray_link = link.clone();
        let on_tray = move |action| tray_link.send(UiEvent::Tray(action));
        if let Err(e) = tray::spawn(
            on_tray,
            strings.show,
            strings.quit,
            strings.tray_restore_icons,
        ) {
            logging::log(&format!("tray: {e}"));
        }

        let shell = Self {
            state: AppState::empty(config),
            session: Session {
                core: None,
                events,
                init_error,
                diagnostics,
                gpu_label,
                carry: Carry {
                    selection: Selection::Desktop,
                    selected_monitor: 0,
                    restart_needed: false,
                },
                window_pos: None,
                from_tray: false,
                quit: false,
                waker,
                last_status: None,
            },
        };
        (shell, link)
    }

    pub fn set_core(&mut self, core: Option<CoreHandle>) {
        self.session.core = core;
    }

    pub fn quit_requested(&self) -> bool {
        self.session.quit
    }

    pub fn stop_worker(&mut self) {
        self.session.stop_worker();
    }

    /// Opens the window and blocks until it closes, which also drops the egui context
    /// and the OpenGL context behind it.
    pub fn run_window(&mut self) -> eframe::Result<()> {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([600.0, 360.0])
                .with_min_inner_size([600.0, 360.0])
                .with_resizable(false)
                .with_maximize_button(false)
                .with_title(APP_TITLE)
                .with_icon(egui::IconData {
                    rgba: branding::icon_rgba(64),
                    width: 64,
                    height: 64,
                }),
            ..Default::default()
        };
        let result = eframe::run_native(
            APP_TITLE,
            options,
            Box::new(|cc| Ok(Box::new(App::new(cc, self)) as Box<dyn eframe::App + '_>)),
        );
        self.session.waker.attach(None);
        result
    }

    /// Blocks while the app sits in the tray, until the user asks for the window or to quit.
    pub fn wait_in_tray(&mut self) -> TrayAction {
        let mut msg = MSG::default();
        loop {
            while let Ok(event) = self.session.events.try_recv() {
                match event {
                    UiEvent::State(state) => {
                        self.session.note_status(&state);
                        self.state = *state;
                    }
                    UiEvent::Tray(TrayAction::Show) => {
                        self.session.from_tray = true;
                        return TrayAction::Show;
                    }
                    UiEvent::Tray(TrayAction::Quit) => return TrayAction::Quit,
                    UiEvent::Tray(TrayAction::RestoreIcons(key)) => {
                        if let Some(core) = &self.session.core {
                            let _ = core.tx.send(Command::RestoreIconLayout(key));
                        }
                    }
                }
            }
            // Pump messages rather than block on the channel: once a window has existed,
            // winit keeps a hidden top-level window on this thread, and one that never
            // answers stalls system-wide broadcasts.
            unsafe {
                // A leftover WM_QUIT from the destroyed egui window is not a user request.
                // Treating it as one drops the tray and the worker without a trace.
                let result = GetMessageW(&mut msg, None, 0, 0).0;
                if result < 0 {
                    logging::log("tray: GetMessageW falhou");
                    return TrayAction::Quit;
                }
                if result == 0 {
                    logging::log("tray: WM_QUIT ignorado no modo bandeja");
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

