//! RAM sticks driven through the elevated `embersync-smbus` helper. The service itself never touches
//! the SMBus; it only sends colour frames for sticks the helper has identified.

use crate::driver::{Driver, HwError};
use crate::transport::TransportError;
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::ipc::smbus::{Request, Response, Stick, pipe_name};
use embersync_core::ipc::{read_frame, write_frame};
use std::sync::{Arc, Mutex};

/// RAM refresh rate (frames per second), set from the user's render settings.
static RAM_FPS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(10);

/// Set the RAM refresh rate (clamped to 1..=15 fps).
pub fn set_ram_fps(fps: u8) {
    RAM_FPS.store(fps.clamp(1, 15), std::sync::atomic::Ordering::Relaxed);
}

/// Minimum time between RAM colour frames at the current setting.
pub fn ram_frame_interval() -> std::time::Duration {
    std::time::Duration::from_millis(1000 / RAM_FPS.load(std::sync::atomic::Ordering::Relaxed).max(1) as u64)
}

pub type HelperConn = Arc<Mutex<std::fs::File>>;

/// Connect to the helper and list its sticks. `None` if the helper isn't running.
pub fn connect() -> Option<(HelperConn, Vec<Stick>)> {
    let mut pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_name())
        .ok()?;
    write_frame(&mut pipe, &Request::List).ok()?;
    match read_frame(&mut pipe).ok()? {
        Response::Sticks { sticks } => Some((Arc::new(Mutex::new(pipe)), sticks)),
        _ => None,
    }
}

/// Open a separate helper connection for motherboard sensor reads. `None` if it isn't running.
pub fn connect_sensors() -> Option<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_name())
        .ok()
}

/// Ask the helper for one fan/temperature reading. `Err` carries the helper's explanation;
/// `Err("")` means the connection is gone.
pub fn read_sensors(pipe: &mut std::fs::File) -> Result<embersync_core::ipc::HwSensors, String> {
    write_frame(pipe, &Request::Sensors).map_err(|_| String::new())?;
    match read_frame(pipe).map_err(|_| String::new())? {
        Response::Sensors { sensors } => Ok(sensors),
        Response::Error { message } => Err(message),
        _ => Err("unexpected helper response".into()),
    }
}

/// Send fan control settings (replaces the previous set; also refreshes the helper's lease).
pub fn send_fans(pipe: &mut std::fs::File, fans: &[embersync_core::fans::FanSetting]) -> Result<(), String> {
    write_frame(pipe, &Request::SetFans { fans: fans.to_vec() }).map_err(|_| String::new())?;
    match read_frame(pipe).map_err(|_| String::new())? {
        Response::Ok => Ok(()),
        Response::Error { message } => Err(message),
        _ => Err("unexpected helper response".into()),
    }
}

pub struct RamStick {
    conn: HelperConn,
    addr: u8,
    key: String,
    info: DeviceInfo,
}

impl RamStick {
    pub fn new(conn: HelperConn, stick: &Stick, slot: usize) -> Self {
        let info = DeviceInfo {
            id: DeviceId(format!("crucial-ballistix:smbus:{:02x}", stick.addr)),
            name: format!("Crucial Ballistix RGB (stick {})", slot + 1),
            vendor: "Crucial".into(),
            kind: DeviceKind::Memory,
            driver: "crucial-ballistix".into(),
            connection: Connection::Usb { vid: 0, pid: stick.addr as u16, interface: -1 },
            support: SupportLevel::Verified,
            firmware: (!stick.version.is_empty()).then(|| stick.version.clone()),
            zones: vec![Zone::linear("leds", "LEDs", crate::drivers::crucial::LEDS as u16)],
            capabilities: Capabilities { direct_lighting: true, firmware_info: true, ..Default::default() },
            settings: vec![],
            notes: vec![
                "Controlled through the PawnIO driver by EmberSync's RAM helper. EmberSync never writes to the memory's SPD chip.".into(),
            ],
        };
        Self {
            conn,
            addr: stick.addr,
            key: format!("smbus:{:02x}", stick.addr),
            info,
        }
    }
}

impl Driver for RamStick {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    /// Each frame costs ~7 ms of SMBus time per stick, which the driver spends busy-waiting.
    /// The default 10 fps keeps animated effects smooth on 8 diffused LEDs at a fraction of the CPU.
    fn min_frame_interval(&self) -> Option<std::time::Duration> {
        Some(ram_frame_interval())
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let mut pipe = self
            .conn
            .lock()
            .map_err(|_| HwError::Protocol("helper connection poisoned".into()))?;
        let gone = |_| HwError::Transport(TransportError::Disconnected);
        write_frame(
            &mut *pipe,
            &Request::SetColors {
                addr: self.addr,
                colors: colors.to_vec(),
            },
        )
        .map_err(gone)?;
        match read_frame(&mut *pipe).map_err(gone)? {
            Response::Ok => Ok(()),
            Response::Error { message } => Err(HwError::Protocol(message)),
            _ => Err(HwError::Protocol("unexpected helper response".into())),
        }
    }
}
