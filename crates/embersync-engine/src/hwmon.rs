//! Motherboard fans and temperatures via the elevated helper.
//!
//! - Sensor readings are polled **only while needed** (the UI is open or a temperature-driven
//!   effect is running); otherwise this thread just sleeps, so idle CPU stays at zero.
//! - Fan control settings are sent to the helper when they change and re-sent every 5 s while any
//!   fan is controlled. The helper treats that as a lease: no refresh for 15 s (service hung or
//!   gone) and it hands every fan back to the BIOS.

use embersync_core::fans::FanSetting;
use embersync_core::ipc::HwSensors;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(2);
/// Readings older than this are not shown.
const FRESH: Duration = Duration::from_secs(10);
/// Keep polling for this long after the last request for data.
const DEMAND_WINDOW_MS: u64 = 15_000;
/// Re-send fan settings this often while any fan is controlled (the helper's lease is 15 s).
const FAN_REFRESH: Duration = Duration::from_secs(5);

struct Monitor {
    start: Instant,
    demand_ms: AtomicU64,
    latest: Mutex<Option<(Instant, HwSensors)>>,
    /// Current fan settings and a generation counter bumped on every change.
    fans: Mutex<(Vec<FanSetting>, u64)>,
    fan_error: Mutex<Option<String>>,
}

fn monitor() -> &'static Monitor {
    static M: OnceLock<Monitor> = OnceLock::new();
    M.get_or_init(|| Monitor {
        start: Instant::now(),
        demand_ms: AtomicU64::new(0),
        latest: Mutex::new(None),
        fans: Mutex::new((Vec::new(), 0)),
        fan_error: Mutex::new(None),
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

/// Replace the fan settings (only non-BIOS fans need to be listed).
pub fn set_fans(fans: Vec<FanSetting>) {
    let mut g = monitor().fans.lock().unwrap();
    if g.0 != fans {
        g.0 = fans;
        g.1 += 1;
    }
}

/// Why fan control isn't working, if the helper refused it.
pub fn fan_error() -> Option<String> {
    monitor().fan_error.lock().ok()?.clone()
}

/// Start the background poller (once per process).
pub fn spawn() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("hwmon".into()).spawn(run);
    });
}

fn run() {
    use embersync_hw::drivers::smbus_proxy::{connect_sensors, read_sensors, send_fans};
    let m = monitor();
    let mut conn: Option<std::fs::File> = None;
    let mut last_error = String::new();
    let mut sensors_backoff: Option<Instant> = None;
    let mut sent_gen = 0u64;
    let mut last_fan_send: Option<Instant> = None;
    loop {
        std::thread::sleep(POLL);
        let now = m.start.elapsed().as_millis() as u64;
        let wanted = m.demand_ms.load(Ordering::Relaxed);
        let want_sensors = wanted != 0
            && now.saturating_sub(wanted) <= DEMAND_WINDOW_MS
            && sensors_backoff.is_none_or(|t| t.elapsed() > Duration::from_secs(60));
        let (fans, generation) = m.fans.lock().unwrap().clone();
        // Send when changed (also an empty list once, to hand fans back) or to refresh the lease.
        let send = generation != sent_gen
            || (!fans.is_empty() && last_fan_send.is_none_or(|t| t.elapsed() >= FAN_REFRESH));
        if !send && !want_sensors {
            conn = None; // don't hold a helper connection while nobody needs it
            continue;
        }
        if conn.is_none() {
            conn = connect_sensors();
        }
        let Some(pipe) = conn.as_mut() else { continue };
        if send {
            match send_fans(pipe, &fans) {
                Ok(()) => {
                    sent_gen = generation;
                    last_fan_send = Some(Instant::now());
                    *m.fan_error.lock().unwrap() = None;
                }
                Err(e) if e.is_empty() => {
                    conn = None;
                    continue;
                }
                Err(e) => {
                    tracing::warn!(reason = %e, "fan control refused by the helper");
                    sent_gen = generation; // don't hammer; retried on the next change
                    *m.fan_error.lock().unwrap() = Some(e);
                }
            }
        }
        if want_sensors {
            match read_sensors(pipe) {
                Ok(s) => {
                    *m.latest.lock().unwrap() = Some((Instant::now(), s));
                    last_error.clear();
                    sensors_backoff = None;
                }
                Err(e) if e.is_empty() => conn = None,
                Err(e) => {
                    if e != last_error {
                        tracing::info!(reason = %e, "motherboard sensors unavailable");
                        last_error = e;
                    }
                    // The helper said why (e.g. unsupported chip); ask again much later.
                    sensors_backoff = Some(Instant::now());
                }
            }
        }
    }
}
