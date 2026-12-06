//! Per-device I/O workers.
//!
//! Each driver lives on its own small thread (128 KiB stack, blocked on a condvar when idle — no
//! CPU). The engine hands it frames through a single-slot mailbox: if a device is slower than the
//! frame rate, intermediate frames are dropped (latest wins) instead of queueing. A slow, hung or
//! failing device therefore never delays the engine or any other device.

use embersync_core::Rgb;
use embersync_core::device::DeviceInfo;
use embersync_core::settings::SettingValue;
use embersync_hw::{Driver, HwError};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const CALL_TIMEOUT: Duration = Duration::from_secs(4);
const ERROR_BACKOFF: Duration = Duration::from_secs(10);

enum Cmd {
    Apply(String, SettingValue),
    Status,
    Resize(String, u16),
}

enum Reply {
    Done(Result<(), HwError>),
    Status(Result<Vec<(String, SettingValue)>, HwError>),
    Resized(Result<DeviceInfo, HwError>),
}

#[derive(Default)]
struct State {
    frame: Option<Vec<Rgb>>,
    spare: Vec<Rgb>,
    cmds: VecDeque<(Cmd, Sender<Reply>)>,
    busy: bool,
    stop: bool,
    gone: bool,
    last_error: Option<String>,
    write_us: u32,
    writes: u64,
    paused_until: Option<Instant>,
}

struct Shared {
    m: Mutex<State>,
    cv: Condvar,
}

pub struct DeviceHandle {
    info: DeviceInfo,
    hw_key: String,
    keepalive: Option<Duration>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl DeviceHandle {
    pub fn spawn(driver: Box<dyn Driver>) -> Self {
        let info = driver.info().clone();
        let hw_key = driver.hw_key().to_string();
        let keepalive = driver.keepalive();
        let shared = Arc::new(Shared {
            m: Mutex::new(State::default()),
            cv: Condvar::new(),
        });
        let s2 = shared.clone();
        let thread = std::thread::Builder::new()
            .name(format!("dev-{}", info.driver))
            .stack_size(128 * 1024)
            .spawn(move || worker(driver, s2))
            .ok();
        Self {
            info,
            hw_key,
            keepalive,
            shared,
            thread,
        }
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }
    pub fn hw_key(&self) -> &str {
        &self.hw_key
    }
    pub fn keepalive(&self) -> Option<Duration> {
        self.keepalive
    }

    /// Post a frame (non-blocking, latest wins). Reuses buffers: no allocation in steady state.
    pub fn submit(&self, colors: &[Rgb]) {
        let mut st = self.shared.m.lock().unwrap();
        let mut buf = st.frame.take().unwrap_or_else(|| std::mem::take(&mut st.spare));
        buf.clear();
        buf.extend_from_slice(colors);
        st.frame = Some(buf);
        drop(st);
        self.shared.cv.notify_one();
    }

    fn call(&self, cmd: Cmd) -> Option<Reply> {
        let (tx, rx): (Sender<Reply>, Receiver<Reply>) = channel();
        {
            let mut st = self.shared.m.lock().unwrap();
            if st.gone {
                return None;
            }
            st.cmds.push_back((cmd, tx));
        }
        self.shared.cv.notify_one();
        rx.recv_timeout(CALL_TIMEOUT).ok()
    }

    pub fn apply_setting(&self, key: &str, v: &SettingValue) -> Result<(), HwError> {
        match self.call(Cmd::Apply(key.into(), v.clone())) {
            Some(Reply::Done(r)) => r,
            _ => Err(HwError::Protocol("device did not respond in time".into())),
        }
    }

    pub fn read_status(&self) -> Result<Vec<(String, SettingValue)>, HwError> {
        match self.call(Cmd::Status) {
            Some(Reply::Status(r)) => r,
            _ => Err(HwError::Protocol("device did not respond in time".into())),
        }
    }

    pub fn resize_zone(&mut self, zone: &str, leds: u16) -> Result<(), HwError> {
        match self.call(Cmd::Resize(zone.into(), leds)) {
            Some(Reply::Resized(Ok(info))) => {
                self.info = info;
                Ok(())
            }
            Some(Reply::Resized(Err(e))) => Err(e),
            _ => Err(HwError::Protocol("device did not respond in time".into())),
        }
    }

    pub fn is_gone(&self) -> bool {
        self.shared.m.lock().unwrap().gone
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.m.lock().unwrap().last_error.clone()
    }

    pub fn write_us(&self) -> u32 {
        self.shared.m.lock().unwrap().write_us
    }

    /// Total frames actually written to the device.
    pub fn writes(&self) -> u64 {
        self.shared.m.lock().unwrap().writes
    }

    /// Wait until the mailbox is empty and the worker idle (tests, shutdown).
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut st = self.shared.m.lock().unwrap();
        while (st.frame.is_some() || st.busy || !st.cmds.is_empty()) && !st.gone {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            st = self.shared.cv.wait_timeout(st, left).unwrap().0;
        }
        true
    }
}

impl Drop for DeviceHandle {
    fn drop(&mut self) {
        self.wait_idle(Duration::from_millis(500));
        self.shared.m.lock().unwrap().stop = true;
        self.shared.cv.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker(mut driver: Box<dyn Driver>, shared: Arc<Shared>) {
    let mut errors_in_row = 0u32;
    loop {
        let (cmd, frame) = {
            let mut st = shared.m.lock().unwrap();
            loop {
                if st.stop {
                    drop(st);
                    driver.shutdown();
                    return;
                }
                let paused = st.paused_until.is_some_and(|p| p > Instant::now());
                if !st.cmds.is_empty() || (st.frame.is_some() && !paused) {
                    break;
                }
                st = match st.paused_until {
                    Some(p) if paused => shared.cv.wait_timeout(st, p - Instant::now()).unwrap().0,
                    _ => shared.cv.wait(st).unwrap(),
                };
            }
            st.busy = true;
            let cmd = st.cmds.pop_front();
            let frame = if cmd.is_none() { st.frame.take() } else { None };
            (cmd, frame)
        };
        if let Some((cmd, reply)) = cmd {
            let r = match cmd {
                Cmd::Apply(k, v) => Reply::Done(driver.apply_setting(&k, &v)),
                Cmd::Status => Reply::Status(driver.read_status()),
                Cmd::Resize(z, n) => Reply::Resized(driver.resize_zone(&z, n).map(|_| driver.info().clone())),
            };
            let _ = reply.send(r);
        }
        let mut result = None;
        let mut elapsed = 0;
        if let Some(f) = &frame {
            let t0 = Instant::now();
            result = Some(driver.set_colors(f));
            elapsed = t0.elapsed().as_micros() as u32;
        }
        let mut st = shared.m.lock().unwrap();
        st.busy = false;
        if let Some(f) = frame {
            st.spare = f;
        }
        match result {
            Some(Ok(())) => {
                errors_in_row = 0;
                st.writes += 1;
                // Slow buses (e.g. RAM on SMBus): hold further frames until the interval passes;
                // newer frames replace older ones in the mailbox meanwhile.
                if let Some(min) = driver.min_frame_interval() {
                    st.paused_until =
                        Some(Instant::now() + min.saturating_sub(Duration::from_micros(elapsed as u64)));
                }
                st.last_error = None;
                st.write_us = if st.write_us == 0 {
                    elapsed
                } else {
                    (st.write_us * 7 + elapsed) / 8
                };
            }
            Some(Err(e)) => {
                errors_in_row += 1;
                st.last_error = Some(e.to_string());
                if e.is_disconnect() {
                    st.gone = true;
                    tracing::info!(device = %driver.info().name, "device disconnected");
                } else if errors_in_row >= 5 {
                    tracing::warn!(device = %driver.info().name, error = %e, "pausing device after repeated errors");
                    st.paused_until = Some(Instant::now() + ERROR_BACKOFF);
                    errors_in_row = 0;
                }
            }
            None => {}
        }
        drop(st);
        shared.cv.notify_all();
    }
}
