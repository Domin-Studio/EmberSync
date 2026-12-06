//! External inputs for reactive effects. Each provider runs on its own thread **only while an active
//! effect needs it** — with a static effect, no audio is captured, no screen is read, no sensors
//! are sampled.

#[cfg(windows)]
mod audio;
mod fft;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod sensors;

pub use fft::{BANDS, SpectrumAnalyzer};

use embersync_core::Rgb;
use embersync_core::effect::InputSource;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, Default)]
pub struct AudioData {
    /// Overall level 0..=1.
    pub level: f32,
    /// Log-spaced frequency bands, low to high, 0..=1.
    pub bands: [f32; BANDS],
}

#[derive(Debug, Clone, Default)]
pub struct ScreenData {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<Rgb>,
}

#[derive(Debug, Clone, Default)]
pub struct SensorData {
    pub cpu_load: Option<f32>,
    pub mem_load: Option<f32>,
    /// Highest ACPI thermal zone temperature in °C, if Windows exposes one.
    pub cpu_temp: Option<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct InputFrame {
    pub audio: AudioData,
    pub screen: ScreenData,
    pub sensors: SensorData,
}

struct Provider<T> {
    shared: Arc<Mutex<T>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
}

impl<T> Drop for Provider<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[allow(dead_code)] // unused on non-Windows targets
fn spawn<T: Default + Send + 'static>(
    name: &str,
    f: impl FnOnce(Arc<Mutex<T>>, Arc<AtomicBool>) -> Result<(), String> + Send + 'static,
) -> Provider<T> {
    let shared = Arc::new(Mutex::new(T::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let error = Arc::new(Mutex::new(None));
    let (s, st, er) = (shared.clone(), stop.clone(), error.clone());
    let handle = std::thread::Builder::new()
        .name(format!("input-{name}"))
        .stack_size(256 * 1024)
        .spawn(move || {
            if let Err(e) = f(s, st) {
                tracing::warn!(error = %e, "input provider stopped");
                *er.lock().unwrap() = Some(e);
            }
        })
        .ok();
    Provider {
        shared,
        stop,
        handle,
        error,
    }
}

#[derive(Default)]
pub struct InputManager {
    audio: Option<Provider<AudioData>>,
    screen: Option<Provider<ScreenData>>,
    sensors: Option<Provider<SensorData>>,
}

impl InputManager {
    /// Start providers that are needed, stop the ones that are not.
    pub fn set_demand(&mut self, needs: &HashSet<InputSource>) {
        #[cfg(windows)]
        {
            toggle(&mut self.audio, needs.contains(&InputSource::Audio), || {
                spawn("audio", audio::run)
            });
            toggle(&mut self.screen, needs.contains(&InputSource::Screen), || {
                spawn("screen", screen::run)
            });
            toggle(&mut self.sensors, needs.contains(&InputSource::Sensors), || {
                spawn("sensors", sensors::run)
            });
        }
        #[cfg(not(windows))]
        let _ = needs;
    }

    /// Copy the latest data into `frame`, reusing its buffers.
    pub fn snapshot(&self, frame: &mut InputFrame) {
        if let Some(p) = &self.audio {
            frame.audio = p.shared.lock().unwrap().clone();
        }
        if let Some(p) = &self.screen {
            let s = p.shared.lock().unwrap();
            frame.screen.width = s.width;
            frame.screen.height = s.height;
            frame.screen.pixels.clear();
            frame.screen.pixels.extend_from_slice(&s.pixels);
        }
        if let Some(p) = &self.sensors {
            frame.sensors = p.shared.lock().unwrap().clone();
        }
    }

    pub fn active(&self) -> Vec<String> {
        let mut v = Vec::new();
        let mut push = |name: &str, err: Option<String>| {
            v.push(match err {
                Some(e) => format!("{name} (error: {e})"),
                None => name.to_string(),
            })
        };
        if let Some(p) = &self.audio {
            push("audio", p.error.lock().unwrap().clone());
        }
        if let Some(p) = &self.screen {
            push("screen", p.error.lock().unwrap().clone());
        }
        if let Some(p) = &self.sensors {
            push("sensors", p.error.lock().unwrap().clone());
        }
        v
    }
}

#[allow(dead_code)]
fn toggle<T>(slot: &mut Option<Provider<T>>, want: bool, start: impl FnOnce() -> Provider<T>) {
    match (slot.is_some(), want) {
        (false, true) => *slot = Some(start()),
        (true, false) => *slot = None, // Drop joins the thread
        _ => {}
    }
}
