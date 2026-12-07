//! Service <-> UI protocol.
//!
//! Transport: a per-user Windows named pipe (`\.\pipe\EmberSync.<user>`, remote clients rejected).
//! Framing: 4-byte little-endian length followed by a JSON document. Request/response only — the UI
//! asks for state when it is visible, so the service does no work for a closed UI.

use crate::Rgb;
use crate::config::{NetworkDevice, OpenRgbBridge, RenderSettings};
use crate::device::{DeviceId, DeviceInfo};
use crate::effect::{EffectDescriptor, LightingState};
use crate::layout::Placement;
use crate::profile::Profile;
use crate::settings::SettingValue;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::io::{Read, Write};

pub const PROTOCOL_VERSION: u32 = 1;
/// Hard cap on a single frame, so a corrupt length prefix cannot make us allocate gigabytes.
pub const MAX_FRAME: usize = 8 * 1024 * 1024;

pub fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_else(|_| "user".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(32)
        .collect();
    format!(r"\\.\pipe\EmberSync.{user}")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Hello {
        client: String,
        protocol: u32,
    },
    GetState,
    /// Current LED colours for the preview, only sent while the Layout/Home page is visible.
    GetFrame,
    ListEffects,
    SetLighting {
        lighting: LightingState,
    },
    SetBrightness {
        brightness: u8,
    },
    ActivateProfile {
        id: String,
    },
    SaveProfile {
        profile: Profile,
    },
    DeleteProfile {
        id: String,
    },
    SetDeviceSetting {
        device: DeviceId,
        key: String,
        value: SettingValue,
    },
    RefreshDeviceStatus {
        device: DeviceId,
    },
    SetPlacement {
        device: DeviceId,
        placement: Placement,
    },
    ResizeZone {
        device: DeviceId,
        zone: String,
        leds: u16,
    },
    SetDeviceEnabled {
        device: DeviceId,
        enabled: bool,
    },
    RenameDevice {
        device: DeviceId,
        name: String,
    },
    Identify {
        device: DeviceId,
    },
    Rescan,
    SetNetworkDevices {
        devices: Vec<NetworkDevice>,
    },
    SetOpenRgb {
        bridge: OpenRgbBridge,
    },
    SetRender {
        render: RenderSettings,
    },
    SetDemoDevices {
        enabled: bool,
    },
    SetRamLighting {
        enabled: bool,
    },
    /// Pause, rotation, shuffle and favourites.
    SetPlayback {
        playback: crate::config::Playback,
    },
    /// Switch effect: `1` next, `-1` previous, `0` random (favourites first, if any).
    StepEffect {
        direction: i8,
    },
    /// Fan control for one fan (`fan` = pin name). `FanMode::Bios` hands it back to the BIOS.
    SetFanMode {
        fan: String,
        mode: crate::fans::FanMode,
    },
    ReloadPlugins,
    SetPluginEnabled {
        id: String,
        enabled: bool,
    },
    SetPluginPermissions {
        id: String,
        granted: Vec<String>,
    },
    SetDeveloperMode {
        enabled: bool,
    },
    GetPluginLog {
        id: String,
    },
    GetDiagnostics,
    /// Restore default settings (profiles, layout, effects, fans). Keeps the one-time hardware
    /// setup state; the previous settings remain in the automatic `.bak` backup.
    ResetSettings,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Response {
    Ok,
    Error { message: String },
    Hello { service_version: String, protocol: u32 },
    State { state: Box<ServiceState> },
    Frame { frame: FrameSnapshot },
    Effects { effects: Vec<EffectDescriptor> },
    Log { lines: Vec<String> },
    Diagnostics { report: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub info: DeviceInfo,
    pub display_name: String,
    pub enabled: bool,
    pub connected: bool,
    pub placement: Placement,
    /// Last values read from or applied to the device.
    pub values: BTreeMap<String, SettingValue>,
    pub last_error: Option<String>,
    /// Average time per colour write (microseconds) and total writes since the service started.
    #[serde(default)]
    pub write_us: u32,
    #[serde(default)]
    pub writes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub loaded: bool,
    pub requested_permissions: Vec<String>,
    pub granted_permissions: Vec<String>,
    pub effects: Vec<String>,
    pub error: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineStats {
    pub animated: bool,
    pub target_fps: u8,
    pub measured_fps: f32,
    /// Mean render+send time per frame in microseconds.
    pub frame_time_us: u32,
    pub device_writes_per_sec: f32,
    /// Frames skipped because nothing changed (static content dedup).
    pub frames_deduplicated: u64,
    pub working_set_bytes: u64,
    pub private_bytes: u64,
    pub uptime_secs: u64,
    pub active_inputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceState {
    pub service_version: String,
    pub devices: Vec<DeviceEntry>,
    pub profiles: Vec<Profile>,
    pub active_profile: String,
    pub lighting: LightingState,
    pub network_devices: Vec<NetworkDevice>,
    pub openrgb: OpenRgbBridge,
    pub render: RenderSettings,
    pub demo_devices: bool,
    pub ram_lighting: bool,
    pub developer_mode: bool,
    pub plugins: Vec<PluginSummary>,
    pub stats: EngineStats,
    pub warnings: Vec<String>,
    /// Motherboard fans and temperatures, when the elevated helper provides them.
    #[serde(default)]
    pub hw_sensors: Option<HwSensors>,
    /// Pause, rotation and favourites.
    #[serde(default)]
    pub playback: crate::config::Playback,
    /// Fan control setting per fan pin name; fans not listed are under BIOS control.
    #[serde(default)]
    pub fan_modes: std::collections::BTreeMap<String, crate::fans::FanMode>,
}

/// Motherboard monitoring read by the elevated helper.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HwSensors {
    pub chip: String,
    pub fans: Vec<FanReading>,
    pub temps: Vec<TempReading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FanReading {
    /// Chip pin name, e.g. `CPUFAN`.
    pub name: String,
    /// `Some(0)` = stopped or nothing connected; `None` = no valid reading.
    pub rpm: Option<u32>,
    /// Current duty, percent (what the chip drives the fan with).
    #[serde(default)]
    pub duty: Option<u8>,
    /// EmberSync controls this fan (otherwise the BIOS does).
    #[serde(default)]
    pub controlled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempReading {
    pub name: String,
    pub celsius: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameSnapshot {
    pub devices: Vec<DeviceFrame>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceFrame {
    pub device: DeviceId,
    /// Canvas-space LED positions, quantised to 1/1000.
    pub positions: Vec<[u16; 2]>,
    pub colors: Vec<Rgb>,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("frame too large ({0} bytes)")]
    TooLarge(usize),
    #[error("malformed message: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), FrameError> {
    let body = serde_json::to_vec(msg)?;
    if body.len() > MAX_FRAME {
        return Err(FrameError::TooLarge(body.len()));
    }
    let mut buf = Vec::with_capacity(4 + body.len());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?; // single write: message-mode pipes deliver it as one message
    w.flush()?;
    Ok(())
}

pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> Result<T, FrameError> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

/// Blocking client for the service pipe (used by the UI and `embersync-ctl`).
pub struct Client {
    pipe: std::fs::File,
}

impl Client {
    /// Connect, retrying briefly while the pipe is busy or the service is starting.
    pub fn connect(timeout: std::time::Duration) -> std::io::Result<Self> {
        let start = std::time::Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe_name())
            {
                Ok(pipe) => {
                    let mut c = Self { pipe };
                    match c.call(&Request::Hello {
                        client: "embersync".into(),
                        protocol: PROTOCOL_VERSION,
                    }) {
                        Ok(Response::Hello { protocol, .. }) if protocol == PROTOCOL_VERSION => return Ok(c),
                        Ok(_) => {
                            return Err(std::io::Error::other(
                                "service speaks a different protocol version",
                            ));
                        }
                        Err(e) => return Err(std::io::Error::other(e.to_string())),
                    }
                }
                Err(e) if start.elapsed() < timeout => {
                    let _ = e;
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub fn call(&mut self, req: &Request) -> Result<Response, FrameError> {
        write_frame(&mut self.pipe, req)?;
        read_frame(&mut self.pipe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip() {
        let mut buf = Vec::new();
        let req = Request::SetBrightness { brightness: 40 };
        write_frame(&mut buf, &req).unwrap();
        let back: Request = read_frame(&mut buf.as_slice()).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn oversized_length_rejected_without_allocating() {
        let mut buf = (u32::MAX).to_le_bytes().to_vec();
        buf.extend_from_slice(b"{}");
        let r: Result<Request, _> = read_frame(&mut buf.as_slice());
        assert!(matches!(r, Err(FrameError::TooLarge(_))));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        let mut buf = 5u32.to_le_bytes().to_vec();
        buf.extend_from_slice(b"\xff\xfe{]x");
        let r: Result<Request, _> = read_frame(&mut buf.as_slice());
        assert!(matches!(r, Err(FrameError::Json(_))));
    }

    #[test]
    fn pipe_name_is_local_and_sanitised() {
        let name = pipe_name();
        assert!(name.starts_with(r"\\.\pipe\EmberSync."), "{name}");
        assert!(
            name.starts_with("\\\\.\\pipe\\"),
            "must be a local pipe path: {name}"
        );
    }
}

/// Protocol between the service and the elevated SMBus helper (`embersync-smbus.exe`).
/// Deliberately tiny: the helper never exposes raw bus access.
pub mod smbus {
    use crate::Rgb;
    use serde::{Deserialize, Serialize};

    pub fn pipe_name() -> String {
        format!("{}.SMBus", super::pipe_name())
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Stick {
        /// SMBus address of an identified, confirmed controller.
        pub addr: u8,
        pub version: String,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    pub enum Request {
        List,
        SetColors {
            addr: u8,
            colors: Vec<Rgb>,
        },
        /// Read motherboard fans and temperatures once.
        Sensors,
        /// Fan control settings (replaces the previous set). Must be re-sent within 15 s or the
        /// helper hands every fan back to the BIOS (lease).
        SetFans {
            fans: Vec<crate::fans::FanSetting>,
        },
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum Response {
        Sticks { sticks: Vec<Stick> },
        Sensors { sensors: super::HwSensors },
        Ok,
        Error { message: String },
    }
}
