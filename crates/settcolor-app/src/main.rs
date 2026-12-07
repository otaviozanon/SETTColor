mod app;
mod autostart;
mod i18n;
mod icons;
mod logging;
mod processes;
mod single_instance;
mod tray;

use app::{App, CoreHandle};
use settcolor_core::backend::ColorBackend;
use settcolor_core::backend::detect::detect;
use settcolor_core::config;
use settcolor_core::events::{self, SystemEvent};
use settcolor_core::resolution::Win32Resolution;
use settcolor_core::worker::{AppState, Command, Worker};
use single_instance::InstanceGuard;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|arg| arg == "-minimized");
    let diagnose = args.iter().any(|arg| arg == "--diagnose");

    let _guard = match InstanceGuard::acquire() {
        Some(guard) => guard,
        None => {
            single_instance::message_box("SETTColor já está em execução.", "SETTColor");
            return Ok(());
        }
    };

    let load = config::load(&config::config_path());
    for notice in &load.notices {
        logging::log(notice);
    }
    let config = load.config;

    if diagnose {
        match detect(config.gpu) {
            Ok(mut detection) => {
                print!("{}", detection.diagnostics);
                match detection.backend.displays() {
                    Ok(displays) => {
                        for display in displays {
                            println!(
                                "{:?}\t{}\t{}\tprimary={}\tsat={:?}",
                                detection.backend.vendor(),
                                display.device,
                                display.name,
                                display.primary,
                                display.caps.saturation
                            );
                        }
                    }
                    Err(e) => println!("displays: {e}"),
                }
            }
            Err(e) => println!("{e}"),
        }
        return Ok(());
    }

    let mut init_error = None;
    let diagnostics;
    let mut gpu_label = String::from("—");
    let backend: Option<Box<dyn ColorBackend>> = match detect(config.gpu) {
        Ok(detection) => {
            gpu_label = format!("{:?}", detection.backend.vendor());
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

    if let Err(e) = events::spawn(event_tx) {
        logging::log(&format!("event thread: {e}"));
    }

    let bridge_tx = cmd_tx.clone();
    std::thread::spawn(move || {
        while let Ok(event) = event_rx.recv() {
            let command = match event {
                SystemEvent::Focus(fg) => Command::Foreground(fg),
                SystemEvent::ToggleBoost => Command::ToggleBoost,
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
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([700.0, 400.0])
            .with_min_inner_size([620.0, 360.0])
            .with_title(app_title),
        ..Default::default()
    };

    eframe::run_native(
        app_title,
        options,
        Box::new(move |cc| {
            let app_config = worker_config.clone();
            let core = backend.map(|backend| {
                let ctx = cc.egui_ctx.clone();
                let thread_config = worker_config.clone();
                let config_path = config_path.clone();
                std::thread::Builder::new()
                    .name("settcolor-worker".into())
                    .spawn(move || {
                        let mut worker =
                            match Worker::new(backend, Win32Resolution, thread_config.clone()) {
                                Ok(worker) => worker,
                                Err(e) => {
                                    logging::log(&format!("worker init: {e}"));
                                    let _ = state_tx.send(AppState {
                                        displays: Vec::new(),
                                        active_profile: None,
                                        active_index: None,
                                        boost: true,
                                        hotkey_ok: true,
                                        config: thread_config,
                                        warnings: vec![e],
                                    });
                                    return;
                                }
                            };
                        let _ = state_tx.send(worker.state());
                        let mut last_save = Instant::now();
                        while let Ok(first) = cmd_rx.recv() {
                            let mut commands = vec![first];
                            while let Ok(next) = cmd_rx.try_recv() {
                                commands.push(next);
                            }
                            let mut shutdown = false;
                            for command in commands {
                                match command {
                                    Command::Shutdown => shutdown = true,
                                    other => worker.handle(other),
                                }
                            }
                            if shutdown {
                                worker.restore_on_exit();
                                if let Err(e) = config::save(&worker.config, &config_path) {
                                    logging::log(&format!("save config: {e}"));
                                }
                                let _ = state_tx.send(worker.state());
                                break;
                            }
                            if worker.take_dirty()
                                && last_save.elapsed() > Duration::from_millis(500)
                            {
                                last_save = Instant::now();
                                if let Err(e) = config::save(&worker.config, &config_path) {
                                    logging::log(&format!("save config: {e}"));
                                }
                            }
                            let _ = state_tx.send(worker.state());
                            ctx.request_repaint();
                        }
                    })
                    .ok()?;

                Some(CoreHandle {
                    tx: cmd_tx.clone(),
                    rx: state_rx,
                })
            });

            let core = match core {
                Some(core) => core,
                None => {
                    let _ = cmd_tx.send(Command::Shutdown);
                    None
                }
            };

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
    )
}
