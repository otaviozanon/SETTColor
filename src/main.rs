#![windows_subsystem = "windows"]

mod backend;
mod config;
mod gamma;
mod logging;
mod model;
mod night;
mod profile;
mod transfer;
mod ui;
mod win;
mod worker;

use backend::ColorBackend;
use backend::detect::detect;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use ui::{App, CoreHandle};
use win::events::{self, SystemEvent};
use win::gamma::Win32Gamma;
use win::message_box;
use win::resolution::Win32Resolution;
use win::single_instance::InstanceGuard;
use worker::{AppState, Command, FocusDebounce, Worker};

const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
const NIGHT_TICK: Duration = Duration::from_secs(30);
const NIGHT_FADE_TICK: Duration = Duration::from_secs(1);

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|arg| arg == "-minimized");
    let diagnose = args.iter().any(|arg| arg == "--diagnose");
    std::panic::set_hook(Box::new(|info| {
        logging::log(&format!("panic: {info}"));
    }));

    let _guard = match InstanceGuard::acquire() {
        Some(guard) => guard,
        None => {
            message_box("SETTColor já está em execução.", "SETTColor");
            return Ok(());
        }
    };

    let load = config::load(&config::config_path());
    for notice in &load.notices {
        logging::log(notice);
    }
    let config = load.config;

    if diagnose {
        use std::fmt::Write as _;
        let mut text = String::new();
        match detect(config.gpu) {
            Ok(mut detection) => {
                text.push_str(&detection.diagnostics);
                match detection.backend.displays() {
                    Ok(displays) => {
                        for display in displays {
                            let _ = writeln!(
                                text,
                                "{:?}\t{}\t{}\tprimary={}\tsat={:?}",
                                detection.backend.vendor(),
                                display.device,
                                display.name,
                                display.primary,
                                display.caps.range(model::Attr::Saturation)
                            );
                        }
                    }
                    Err(e) => {
                        let _ = writeln!(text, "displays: {e}");
                    }
                }
            }
            Err(e) => {
                let _ = writeln!(text, "{e}");
            }
        }
        let path = config::config_path().with_file_name("diagnostics.txt");
        let _ = std::fs::write(&path, &text);
        if attach_console() {
            print!("{text}");
        } else {
            message_box(
                &format!("Diagnóstico salvo em:\n{}\n\n{}", path.display(), text),
                "SETTColor — diagnóstico",
            );
        }
        return Ok(());
    }

    let mut init_error = None;
    let diagnostics;
    let mut gpu_label = String::from("—");
    let backend: Option<Box<dyn ColorBackend>> = match detect(config.gpu) {
        Ok(detection) => {
            gpu_label = backend::display_adapter_name()
                .unwrap_or_else(|| format!("{:?}", detection.backend.vendor()));
            diagnostics = detection.diagnostics.clone();
            logging::log(&diagnostics);
            Some(detection.backend)
        }
        Err(e) => {
            logging::log(&e);
            diagnostics = e.clone();
            init_error = Some(e);
            None
        }
    };

    let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
    let (state_tx, state_rx) = mpsc::channel::<AppState>();
    let (event_tx, event_rx) = mpsc::channel::<SystemEvent>();

    let hotkeys = events::Hotkeys {
        toggle: &config.hotkey,
        cycle: &config.cycle_hotkey,
        compare: &config.compare_hotkey,
    };
    if let Err(e) = events::spawn(event_tx, hotkeys) {
        logging::log(&format!("event thread: {e}"));
    }

    let bridge_tx = cmd_tx.clone();
    std::thread::spawn(move || {
        while let Ok(event) = event_rx.recv() {
            let command = match event {
                SystemEvent::Focus(fg) => Command::Foreground(fg),
                SystemEvent::ToggleBoost => Command::ToggleBoost,
                SystemEvent::CycleProfile => Command::CycleProfile,
                SystemEvent::Compare(on) => Command::Compare(on),
                SystemEvent::HotkeyStatus(ok) => Command::HotkeyStatus(ok),
            };
            if bridge_tx.send(command).is_err() {
                break;
            }
        }
    });

    let worker_config = config.clone();
    let config_path = config::config_path();
    let app_title = "SETTColor";
    let window_icon = eframe::egui::IconData {
        rgba: ui::branding::icon_rgba(64),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([600.0, 360.0])
            .with_min_inner_size([600.0, 360.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_title(app_title)
            .with_icon(window_icon),
        ..Default::default()
    };

    let result = eframe::run_native(
        app_title,
        options,
        Box::new(move |cc| {
            let app_config = worker_config.clone();
            let core = backend.and_then(|backend| {
                let ctx = cc.egui_ctx.clone();
                let thread_config = worker_config.clone();
                let worker = std::thread::Builder::new()
                    .name("settcolor-worker".into())
                    .spawn(move || {
                        let gamma = Win32Gamma::new();
                        match Worker::new(backend, Win32Resolution, gamma, thread_config.clone()) {
                            Ok(worker) => run_worker(worker, cmd_rx, state_tx, ctx, config_path),
                            Err(e) => {
                                logging::log(&format!("worker init: {e}"));
                                let mut state = AppState::empty(thread_config);
                                state.warnings.push(e);
                                let _ = state_tx.send(state);
                            }
                        }
                    })
                    .ok()?;
                Some(CoreHandle {
                    tx: cmd_tx,
                    rx: state_rx,
                    worker,
                })
            });

            Ok(Box::new(App::new(
                cc,
                core,
                app_config,
                minimized,
                init_error,
                diagnostics,
                gpu_label,
            )) as Box<dyn eframe::App>)
        }),
    );
    if let Err(error) = &result {
        logging::log(&format!("run_native: {error}"));
        message_box(
            &format!("Falha ao iniciar a interface:\n{error}"),
            "SETTColor",
        );
    }
    result
}

fn run_worker(
    mut worker: Worker<Box<dyn ColorBackend>, Win32Resolution, Win32Gamma>,
    commands: Receiver<Command>,
    states: Sender<AppState>,
    ctx: eframe::egui::Context,
    config_path: PathBuf,
) {
    let save = |worker: &Worker<_, _, _>| {
        if let Err(e) = config::save(&worker.config, &config_path) {
            logging::log(&format!("save config: {e}"));
        }
    };
    let _ = states.send(worker.state());
    let mut save_at: Option<Instant> = None;
    let mut focus = FocusDebounce::default();
    let mut night_at = Some(Instant::now());
    let mut night_kelvin = gamma::NEUTRAL_KELVIN;
    loop {
        let deadline = [save_at, focus.deadline(), night_at]
            .into_iter()
            .flatten()
            .min();
        let received = match deadline {
            Some(at) => match commands.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };

        let mut changed = false;
        let mut shutdown = false;
        for command in received.into_iter().chain(commands.try_iter()) {
            match command {
                Command::Shutdown => shutdown = true,
                Command::Foreground(fg) => {
                    let delay = Duration::from_millis(worker.config.focus_delay_ms.into());
                    if let Some(fg) = focus.push(fg, Instant::now(), delay) {
                        changed |= worker.handle(Command::Foreground(fg));
                    }
                }
                Command::SetNight(night) => {
                    night_at = Some(Instant::now());
                    changed |= worker.handle(Command::SetNight(night));
                }
                other => changed |= worker.handle(other),
            }
        }

        if shutdown {
            worker.restore_on_exit();
            save(&worker);
            let _ = states.send(worker.state());
            return;
        }

        let now = Instant::now();
        if let Some(fg) = focus.due(now) {
            changed |= worker.handle(Command::Foreground(fg));
        }
        if night_at.is_some_and(|at| at <= now) {
            let (kelvin, fading) =
                night::kelvin_at(&worker.config.night, win::local_minute_of_day());
            if kelvin != night_kelvin {
                night_kelvin = kelvin;
                changed |= worker.handle(Command::NightKelvin(kelvin));
            }
            night_at = worker
                .config
                .night
                .enabled
                .then(|| now + if fading { NIGHT_FADE_TICK } else { NIGHT_TICK });
        }
        if worker.take_dirty() {
            save_at.get_or_insert(now + SAVE_DEBOUNCE);
        }
        if save_at.is_some_and(|at| at <= now) {
            save(&worker);
            save_at = None;
        }
        if changed {
            let _ = states.send(worker.state());
            ctx.request_repaint();
        }
    }
    if save_at.is_some() {
        save(&worker);
    }
}

fn attach_console() -> bool {
    unsafe {
        use windows::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleWindow,
        };
        if !GetConsoleWindow().is_invalid() {
            return true;
        }
        AttachConsole(ATTACH_PARENT_PROCESS).is_ok()
    }
}
