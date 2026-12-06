//! Motherboard fans and temperatures, polled from the elevated helper **only while needed**
//! (the UI is open or a temperature-driven effect is running). Otherwise this thread just sleeps,
//! so idle CPU stays at zero.

use embersync_core::ipc::HwSensors;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(2);
/// Readings older than this are not shown.
const FRESH: Duration = Duration::from_secs(10);
/// Keep polling for this long after the last request for data.
const DEMAND_WINDOW_MS: u64 = 15_000;

struct Monitor {
    start: Instant,
    demand_ms: AtomicU64,
    latest: Mutex<Option<(Instant, HwSensors)>>,
}

fn monitor() -> &'static Monitor {
    static M: OnceLock<Monitor> = OnceLock::new();
    M.get_or_init(|| Monitor {
        start: Instant::now(),
        demand_ms: AtomicU64::new(0),
        latest: Mutex::new(None),
    })
}

/// Someone wants readings (keeps polling alive for the next ~15 s).
pub fn demand() {
    let m = monitor();
    m.demand_ms
        .store(m.start.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
}

/// The latest fresh reading, if any.
pub fn latest() -> Option<HwSensors> {
    let g = monitor().latest.lock().ok()?;
    g.as_ref()
        .filter(|(t, _)| t.elapsed() < FRESH)
        .map(|(_, s)| s.clone())
}

/// CPU temperature from the motherboard chip, preferring the CPU's own sensor (PECI).
pub fn cpu_temperature() -> Option<f32> {
    let s = latest()?;
    ["CPU", "CPU socket"]
        .iter()
        .find_map(|n| s.temps.iter().find(|t| t.name == *n).map(|t| t.celsius))
}

/// Start the background poller (once per process).
pub fn spawn() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("hwmon".into()).spawn(run);
    });
}

fn run() {
    let m = monitor();
    let mut conn: Option<std::fs::File> = None;
    let mut last_error = String::new();
    loop {
        std::thread::sleep(POLL);
        let now = m.start.elapsed().as_millis() as u64;
        let wanted = m.demand_ms.load(Ordering::Relaxed);
        if wanted == 0 || now.saturating_sub(wanted) > DEMAND_WINDOW_MS {
            conn = None; // don't hold a helper connection while nobody is looking
            continue;
        }
        if conn.is_none() {
            conn = embersync_hw::drivers::smbus_proxy::connect_sensors();
        }
        let Some(pipe) = conn.as_mut() else { continue };
        match embersync_hw::drivers::smbus_proxy::read_sensors(pipe) {
            Ok(s) => {
                *m.latest.lock().unwrap() = Some((Instant::now(), s));
                last_error.clear();
            }
            Err(e) if e.is_empty() => conn = None,
            Err(e) => {
                if e != last_error {
                    tracing::info!(reason = %e, "motherboard sensors unavailable");
                    last_error = e;
                }
                // The helper said why (e.g. unsupported chip); ask again much later.
                conn = None;
                std::thread::sleep(Duration::from_secs(60));
            }
        }
    }
}
