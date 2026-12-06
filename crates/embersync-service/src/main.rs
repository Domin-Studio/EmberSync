//! EmberSync service: the always-on, lightweight half of EmberSync.
//!
//! Threads (fixed, small): main (tray + OS event window), engine (owns all devices), pipe acceptor,
//! plus one short-lived thread per connected UI client. Input providers (audio/screen/sensors)
//! exist only while an effect needs them. No network access.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ipc_server;
mod platform;

use embersync_core::config::{LoadOutcome, ServiceConfig, load_json, save_json};
use embersync_core::ipc::{Request, Response};
use embersync_core::paths;
use embersync_engine::Engine;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub enum Cmd {
    Req(Request, Sender<Response>),
    Scan,
    Locked(bool),
    Foreground(String),
    Quit,
}

fn init_logging() {
    let dir = paths::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("service.log");
    // Simple size-based rotation at startup: keep one previous log, cap at 2 MB.
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 2 * 1024 * 1024) {
        let _ = std::fs::rename(&file, dir.join("service.1.log"));
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let filter = tracing_subscriber::EnvFilter::try_from_env("EMBERSYNC_LOG")
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(f))
            .init();
    }
    std::panic::set_hook(Box::new(|info| {
        tracing::error!("panic: {info}");
    }));
}

fn engine_thread(
    rx: Receiver<Cmd>,
    tx: std::sync::mpsc::Sender<Cmd>,
    cfg: ServiceConfig,
    warnings: Vec<String>,
) {
    let ram_lighting = cfg.ram_lighting;
    let host = embersync_plugin::host::WasmPluginHost::new(paths::plugins_dir());
    // `--no-hardware`: run without touching USB devices (demo/network devices only).
    let hardware = !std::env::args().any(|a| a == "--no-hardware");
    let mut engine = Engine::new(cfg, Some(Box::new(host)), hardware);
    engine.memory_probe = Some(platform::memory_usage);
    for w in warnings {
        tracing::warn!("{w}");
    }
    engine.scan();
    embersync_engine::hwmon::spawn();
    engine.push_fans(); // re-apply saved fan control (the helper starts with every fan on BIOS)
    // The helper serves RAM lighting and (read-only) motherboard sensors once set up.
    let sensors_ready = paths::data_dir()
        .join("pawnio")
        .join(embersync_hw::pawnio::LPC_MODULE)
        .is_file();
    if ram_lighting || sensors_ready {
        start_ram_helper(tx.clone());
    }
    let cfg_path = paths::service_config();
    let mut pending: Option<(ServiceConfig, Instant)> = None;
    loop {
        let now = Instant::now();
        let sleep = engine.tick(now);
        if let Some(c) = engine.take_dirty_config() {
            // Debounce: dragging a slider must not write the file 60 times a second.
            pending = Some((c, now + Duration::from_millis(800)));
        }
        if let Some((c, due)) = &pending
            && *due <= now
        {
            if let Err(e) = save_json(&cfg_path, c) {
                tracing::error!(error = %e, "saving config failed");
            }
            pending = None;
        }
        let save_wait = pending.as_ref().map(|(_, d)| d.saturating_duration_since(now));
        let wait = match (sleep, save_wait) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let msg = match wait {
            Some(d) => rx.recv_timeout(d),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(Cmd::Req(req, reply)) => {
                let quit = matches!(req, Request::Shutdown);
                let _ = reply.send(engine.handle(req));
                if quit {
                    platform::request_quit();
                }
            }
            Ok(Cmd::Scan) => engine.scan(),
            Ok(Cmd::Locked(l)) => engine.set_locked(l),
            Ok(Cmd::Foreground(exe)) => engine.foreground_app(&exe),
            Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    engine.shutdown();
    if let Some(c) = engine.take_dirty_config().or(pending.map(|p| p.0)) {
        let _ = save_json(&cfg_path, &c);
    }
    tracing::info!("engine stopped");
}

fn main() {
    if !platform::acquire_single_instance() {
        return; // already running
    }
    init_logging();
    tracing::info!(
        version = embersync_core::APP_VERSION,
        "EmberSync service starting"
    );
    let (cfg, outcome) = load_json::<ServiceConfig>(&paths::service_config());
    let mut warnings = Vec::new();
    match outcome {
        LoadOutcome::RestoredFromBackup => {
            warnings.push("Settings were damaged and restored from backup.".into())
        }
        LoadOutcome::RecoveredFromCorruption => {
            warnings.push("Settings were damaged; defaults loaded (damaged file kept as .corrupt-N).".into())
        }
        _ => {}
    }
    let first_run = outcome == LoadOutcome::Defaulted;

    let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
    let engine = std::thread::Builder::new()
        .name("engine".into())
        .spawn({
            let tx = tx.clone();
            move || engine_thread(rx, tx, cfg, warnings)
        })
        .expect("spawn engine");
    ipc_server::spawn(tx.clone());
    let launch_ui =
        (first_run || std::env::args().any(|a| a == "--open")) && !std::env::args().any(|a| a == "--no-ui");
    platform::run_tray(tx.clone(), launch_ui);
    let _ = tx.send(Cmd::Quit);
    let _ = engine.join();
    tracing::info!("EmberSync service stopped");
}

/// Start the elevated RAM helper through its scheduled task (registered once during setup, so no
/// prompt), then trigger a rescan once it has had time to identify the RAM.
fn start_ram_helper(tx: std::sync::mpsc::Sender<Cmd>) {
    use std::os::windows::process::CommandExt;
    let _ = std::thread::Builder::new()
        .name("ram-helper".into())
        .spawn(move || {
            let running = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(embersync_core::ipc::smbus::pipe_name())
                .is_ok();
            if !running {
                let r = std::process::Command::new("schtasks.exe")
                    .args(["/Run", "/TN", embersync_hw::pawnio::HELPER_TASK])
                    .creation_flags(0x0800_0000)
                    .status();
                tracing::info!(
                    ok = r.as_ref().is_ok_and(|s| s.success()),
                    "started RAM helper task"
                );
            }
            for _ in 0..5 {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if tx.send(Cmd::Scan).is_err() {
                    return;
                }
            }
        });
}
