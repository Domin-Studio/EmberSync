//! Device identity, LED geometry and support status.

use crate::settings::SettingDescriptor;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable device identifier, e.g. `asus-aura-usb:0b05:1939:<serial>`.
/// Stable across reboots so per-device settings and layout survive.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(driver: &str, vid: u16, pid: u16, unique: &str) -> Self {
        let unique: String = unique
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(48)
            .collect();
        Self(format!("{driver}:{vid:04x}:{pid:04x}:{unique}"))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Motherboard,
    Gpu,
    Memory,
    Keyboard,
    Mouse,
    Headset,
    Microphone,
    Mousepad,
    LedStrip,
    Cooler,
    Controller,
    Virtual,
    Other,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Motherboard => "Motherboard",
            Self::Gpu => "Graphics card",
            Self::Memory => "Memory",
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::Headset => "Headset",
            Self::Microphone => "Microphone",
            Self::Mousepad => "Mousepad",
            Self::LedStrip => "LED strip",
            Self::Cooler => "Cooler",
            Self::Controller => "RGB controller",
            Self::Virtual => "Virtual device",
            Self::Other => "Device",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Connection {
    Usb { vid: u16, pid: u16, interface: i32 },
    Network { address: String },
    Mock,
    Plugin { plugin_id: String },
}

/// How well a device is supported. Shown verbatim in the UI and the compatibility database.
/// `Verified` may only be set for hardware physically tested by the maintainers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportLevel {
    /// Physically tested on real hardware.
    Verified,
    /// Implemented from documented/open-source protocol knowledge; not physically tested.
    Experimental,
    /// Mock / simulated device for development.
    Simulated,
    /// Provided by a third-party plugin.
    Community,
}

impl SupportLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "Verified on hardware",
            Self::Experimental => "Experimental (untested)",
            Self::Simulated => "Simulated",
            Self::Community => "Community plugin",
        }
    }
}

/// Shape of a zone, used to place its LEDs on the canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ZoneShape {
    /// One colour for the whole zone (e.g. single-zone keyboard backlight).
    Single,
    /// A line of LEDs (strips, fans flattened, mouse light bars).
    Linear,
    /// A rectangular grid; `map[row * width + col]` gives the LED index or `None`.
    Matrix {
        width: u16,
        height: u16,
        map: Vec<Option<u16>>,
    },
    /// Explicit normalised positions (`0.0..=1.0` within the device rectangle).
    Custom { positions: Vec<[f32; 2]> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub shape: ZoneShape,
    pub led_count: u16,
    /// `Some((min, max))` if the user can set the LED count (e.g. ARGB headers).
    pub resizable: Option<(u16, u16)>,
}

impl Zone {
    pub fn single(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            shape: ZoneShape::Single,
            led_count: 1,
            resizable: None,
        }
    }
    pub fn linear(id: &str, name: &str, leds: u16) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            shape: ZoneShape::Linear,
            led_count: leds,
            resizable: None,
        }
    }

    /// Normalised local LED positions within a unit rectangle, appended to `out`.
    /// Zones of one device are stacked vertically in `band` (y0, y1).
    pub fn local_positions(&self, band: (f32, f32), out: &mut Vec<[f32; 2]>) {
        let (y0, y1) = band;
        let ymid = (y0 + y1) * 0.5;
        let n = self.led_count as usize;
        match &self.shape {
            ZoneShape::Single => out.extend(std::iter::repeat_n([0.5, ymid], n)),
            ZoneShape::Linear => {
                for i in 0..n {
                    let x = if n <= 1 { 0.5 } else { (i as f32 + 0.5) / n as f32 };
                    out.push([x, ymid]);
                }
            }
            ZoneShape::Matrix { width, height, map } => {
                let start = out.len();
                out.extend(std::iter::repeat_n([0.5, ymid], n));
                let (w, h) = (*width as usize, *height as usize);
                for row in 0..h {
                    for col in 0..w {
                        if let Some(Some(led)) = map.get(row * w + col)
                            && let Some(slot) = out.get_mut(start + *led as usize)
                        {
                            let x = (col as f32 + 0.5) / w.max(1) as f32;
                            let y = y0 + (y1 - y0) * (row as f32 + 0.5) / h.max(1) as f32;
                            *slot = [x, y];
                        }
                    }
                }
            }
            ZoneShape::Custom { positions } => {
                for i in 0..n {
                    let p = positions.get(i).copied().unwrap_or([0.5, 0.5]);
                    out.push([p[0].clamp(0.0, 1.0), y0 + (y1 - y0) * p[1].clamp(0.0, 1.0)]);
                }
            }
        }
    }
}

/// Feature flags describing what a device integration can do. Used by the UI to decide which
/// tabs to show — irrelevant tabs are hidden rather than shown disabled.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Per-LED software ("direct") lighting control.
    pub direct_lighting: bool,
    /// Driver needs frames re-sent periodically or the device reverts (e.g. some mics).
    pub needs_keepalive: bool,
    pub battery: bool,
    pub dpi: bool,
    pub polling_rate: bool,
    pub button_remap: bool,
    pub onboard_profiles: bool,
    pub audio: bool,
    pub firmware_info: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    pub vendor: String,
    pub kind: DeviceKind,
    /// Driver identifier (`asus-aura-usb`, `razer`, `mock`, `plugin:<id>` …).
    pub driver: String,
    pub connection: Connection,
    pub support: SupportLevel,
    pub firmware: Option<String>,
    pub zones: Vec<Zone>,
    pub capabilities: Capabilities,
    pub settings: Vec<SettingDescriptor>,
    /// Free-form notes: known limitations shown on the device page.
    pub notes: Vec<String>,
}

impl DeviceInfo {
    pub fn led_count(&self) -> usize {
        self.zones.iter().map(|z| z.led_count as usize).sum()
    }

    /// Offset of a zone's first LED within the device's LED buffer.
    pub fn zone_offset(&self, zone_id: &str) -> Option<(usize, usize)> {
        let mut off = 0;
        for z in &self.zones {
            if z.id == zone_id {
                return Some((off, z.led_count as usize));
            }
            off += z.led_count as usize;
        }
        None
    }

    /// Local normalised LED positions for all zones, zones stacked top to bottom.
    pub fn local_positions(&self, out: &mut Vec<[f32; 2]>) {
        let n = self.zones.len().max(1) as f32;
        for (i, z) in self.zones.iter().enumerate() {
            z.local_positions((i as f32 / n, (i as f32 + 1.0) / n), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_is_sanitised() {
        let id = DeviceId::new("razer", 0x1532, 0x023f, r"\\?\hid#vid_1532&pid_023f");
        assert_eq!(id.as_str(), "razer:1532:023f:hidvid_1532pid_023f");
    }

    #[test]
    fn zone_offsets_and_positions() {
        let info = DeviceInfo {
            id: DeviceId("x".into()),
            name: "x".into(),
            vendor: "x".into(),
            kind: DeviceKind::Other,
            driver: "mock".into(),
            connection: Connection::Mock,
            support: SupportLevel::Simulated,
            firmware: None,
            zones: vec![Zone::single("a", "A"), Zone::linear("b", "B", 4)],
            capabilities: Capabilities::default(),
            settings: vec![],
            notes: vec![],
        };
        assert_eq!(info.led_count(), 5);
        assert_eq!(info.zone_offset("b"), Some((1, 4)));
        assert_eq!(info.zone_offset("zz"), None);
        let mut pos = Vec::new();
        info.local_positions(&mut pos);
        assert_eq!(pos.len(), 5);
        assert_eq!(pos[0], [0.5, 0.25]);
        assert!(pos[1][0] < pos[4][0]);
    }

    #[test]
    fn matrix_positions_ignore_bad_indices() {
        let z = Zone {
            id: "m".into(),
            name: "m".into(),
            shape: ZoneShape::Matrix {
                width: 2,
                height: 1,
                map: vec![Some(0), Some(99)],
            },
            led_count: 2,
            resizable: None,
        };
        let mut pos = Vec::new();
        z.local_positions((0.0, 1.0), &mut pos);
        assert_eq!(pos.len(), 2);
        assert_eq!(pos[0], [0.25, 0.5]);
    }
}
