//! Simulated devices: used for demo mode, UI development and engine tests.
//! They are always labelled `Simulated` and never counted as hardware support.

use crate::driver::{Driver, HwError, resize_zone_info, validate_setting};
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::settings::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Shared probe for tests: observe what the engine sent and inject failures.
#[derive(Default, Clone)]
pub struct MockProbe {
    pub writes: Arc<AtomicU64>,
    pub last: Arc<Mutex<Vec<Rgb>>>,
    pub unplugged: Arc<AtomicBool>,
}

pub struct MockDevice {
    info: DeviceInfo,
    key: String,
    probe: MockProbe,
    values: BTreeMap<String, SettingValue>,
}

impl MockDevice {
    pub fn new(info: DeviceInfo, probe: MockProbe) -> Self {
        let key = format!("mock:{}", info.id);
        Self {
            info,
            key,
            probe,
            values: BTreeMap::new(),
        }
    }

    fn base(id: &str, name: &str, kind: DeviceKind, zones: Vec<Zone>) -> DeviceInfo {
        DeviceInfo {
            id: DeviceId(format!("mock:{id}")),
            name: name.into(),
            vendor: "EmberSync (simulated)".into(),
            kind,
            driver: "mock".into(),
            connection: Connection::Mock,
            support: SupportLevel::Simulated,
            firmware: Some("sim-1.0".into()),
            zones,
            capabilities: Capabilities {
                direct_lighting: true,
                ..Default::default()
            },
            settings: vec![],
            notes: vec!["Simulated device for trying EmberSync without hardware.".into()],
        }
    }

    pub fn keyboard() -> DeviceInfo {
        let (w, h) = (22u16, 6u16);
        Self::base(
            "keyboard",
            "Demo Keyboard",
            DeviceKind::Keyboard,
            vec![Zone {
                id: "keys".into(),
                name: "Keys".into(),
                shape: ZoneShape::Matrix {
                    width: w,
                    height: h,
                    map: (0..w * h).map(Some).collect(),
                },
                led_count: w * h,
                resizable: None,
            }],
        )
    }

    pub fn mousepad() -> DeviceInfo {
        Self::base(
            "mousepad",
            "Demo Mousepad",
            DeviceKind::Mousepad,
            vec![Zone::linear("edge", "Edge", 20)],
        )
    }

    pub fn strip() -> DeviceInfo {
        let mut z = Zone::linear("strip", "Strip", 60);
        z.resizable = Some((1, 300));
        Self::base("strip", "Demo LED Strip", DeviceKind::LedStrip, vec![z])
    }

    pub fn mouse() -> DeviceInfo {
        let mut i = Self::base(
            "mouse",
            "Demo Mouse",
            DeviceKind::Mouse,
            vec![Zone::single("logo", "Logo"), Zone::linear("wheel", "Wheel", 1)],
        );
        i.capabilities.dpi = true;
        i.capabilities.polling_rate = true;
        i.capabilities.battery = true;
        i.settings = vec![
            SettingDescriptor {
                key: keys::DPI_STAGES.into(),
                label: "DPI stages".into(),
                group: SettingGroup::Performance,
                kind: SettingKind::DpiStages {
                    min: 100,
                    max: 26000,
                    step: 50,
                    max_stages: 5,
                },
                help: String::new(),
                stored_on_device: true,
                readable: true,
            },
            SettingDescriptor::choice(
                keys::POLLING_RATE,
                "Polling rate",
                SettingGroup::Performance,
                &[(1000, "1000 Hz"), (500, "500 Hz"), (125, "125 Hz")],
            ),
            SettingDescriptor::status(keys::BATTERY, "Battery", SettingGroup::Power),
        ];
        i
    }

    pub fn demo_set(probe: &MockProbe) -> Vec<Box<dyn Driver>> {
        [Self::keyboard(), Self::mouse(), Self::mousepad(), Self::strip()]
            .into_iter()
            .map(|i| Box::new(MockDevice::new(i, probe.clone())) as Box<dyn Driver>)
            .collect()
    }
}

impl Driver for MockDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        if self.probe.unplugged.load(Ordering::Relaxed) {
            return Err(HwError::Transport(crate::transport::TransportError::Disconnected));
        }
        self.probe.writes.fetch_add(1, Ordering::Relaxed);
        let mut last = self.probe.last.lock().unwrap();
        last.clear();
        last.extend_from_slice(colors);
        Ok(())
    }
    fn apply_setting(&mut self, key: &str, value: &SettingValue) -> Result<(), HwError> {
        validate_setting(&self.info, key, value)?;
        self.values.insert(key.into(), value.clone());
        Ok(())
    }
    fn read_status(&mut self) -> Result<Vec<(String, SettingValue)>, HwError> {
        let mut v: Vec<_> = self.values.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        if self.info.capabilities.battery {
            v.push((keys::BATTERY.into(), SettingValue::Int(87)));
        }
        Ok(v)
    }
    fn resize_zone(&mut self, zone: &str, leds: u16) -> Result<(), HwError> {
        resize_zone_info(&mut self.info, zone, leds)
    }
}
