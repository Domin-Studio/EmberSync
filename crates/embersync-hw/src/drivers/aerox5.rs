//! SteelSeries Aerox 5 Wireless — wired (1038:1854) and 2.4 GHz dongle (1038:1852).
//!
//! Protocol facts (clean-room from rivalcfg research, WTFPL; no code copied). Interface 3, HID
//! *output* reports with report ID 0. In wireless mode the first command byte is OR'ed with 0x40.
//! - LED colour (3 zones): `21 01 <zone 0..2> R G B`
//! - DPI presets: `2D <count> <active index> <dpi byte>…` (TrueMove Air lookup table, 100..18000 step 100)
//! - Polling rate: `2B <0=1000 1=500 2=250 3=125>`
//! - Sleep timer: `29 <ms, 3 bytes LE>` (0..20 min) · Dim timer: `23 0F 01 00 00 <ms, 3 bytes LE>` (0..1200 s)
//! - Save to onboard memory: `11 00` (only sent when the user presses "Save to mouse")
//! - Battery: write `92`, read ≥2 bytes: charging = `d[1] & 0x80`, level = `((d[1] & 0x7F) - 1) * 5`

use crate::driver::{Driver, HwError, validate_setting};
use crate::transport::Transport;
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::settings::*;

/// TrueMove Air DPI→byte table, index i = (i+1)*100 DPI.
const DPI_TABLE: [u8; 180] = [
    0x00, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x10, 0x11, 0x12, 0x13,
    0x14, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x23, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39, 0x3A, 0x3B, 0x3C,
    0x3E, 0x3F, 0x40, 0x41, 0x42, 0x44, 0x45, 0x46, 0x47, 0x48, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x50, 0x51,
    0x52, 0x53, 0x54, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5C, 0x5D, 0x5E, 0x5F, 0x60, 0x62, 0x63, 0x64, 0x65,
    0x66, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6E, 0x6F, 0x70, 0x71, 0x72, 0x74, 0x75, 0x76, 0x77, 0x78, 0x7A,
    0x7B, 0x7C, 0x7D, 0x7E, 0x80, 0x81, 0x82, 0x83, 0x84, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8C, 0x8D, 0x8E,
    0x8F, 0x90, 0x92, 0x93, 0x94, 0x95, 0x96, 0x98, 0x99, 0x9A, 0x9B, 0x9C, 0x9E, 0x9F, 0xA0, 0xA1, 0xA2,
    0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6,
    0xB7, 0xB8, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBF, 0xC0, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA,
    0xCB, 0xCC, 0xCD, 0xCF, 0xD0, 0xD1, 0xD2, 0xD3, 0xD5, 0xD6,
];

pub fn dpi_byte(dpi: u32) -> Option<u8> {
    if !(100..=18000).contains(&dpi) || !dpi.is_multiple_of(100) {
        return None;
    }
    DPI_TABLE.get((dpi / 100 - 1) as usize).copied()
}

pub const SAVE_ACTION: &str = "save_onboard";

pub struct Aerox5<T: Transport> {
    t: T,
    key: String,
    info: DeviceInfo,
    wireless: bool,
}

impl<T: Transport> Aerox5<T> {
    pub fn open(
        t: T,
        key: String,
        vid: u16,
        pid: u16,
        name: &str,
        support: SupportLevel,
        wireless: bool,
    ) -> Self {
        let settings = vec![
            SettingDescriptor {
                key: keys::DPI_STAGES.into(),
                label: "DPI stages".into(),
                group: SettingGroup::Performance,
                kind: SettingKind::DpiStages {
                    min: 100,
                    max: 18000,
                    step: 100,
                    max_stages: 5,
                },
                help: "Up to 5 presets; the DPI button on the mouse cycles through them.".into(),
                stored_on_device: true,
                readable: false,
            },
            SettingDescriptor::choice(
                keys::POLLING_RATE,
                "Polling rate",
                SettingGroup::Performance,
                &[
                    (1000, "1000 Hz"),
                    (500, "500 Hz"),
                    (250, "250 Hz"),
                    (125, "125 Hz"),
                ],
            )
            .on_device(),
            SettingDescriptor::range(
                keys::SLEEP_TIMER,
                "Sleep after",
                SettingGroup::Power,
                0,
                20,
                1,
                "min",
            )
            .on_device()
            .with_help("Wireless mode: time without movement before the mouse sleeps (0 = never)."),
            SettingDescriptor::range(
                keys::DIM_TIMER,
                "Dim lighting after",
                SettingGroup::Power,
                0,
                1200,
                30,
                "s",
            )
            .on_device(),
            SettingDescriptor::status(keys::BATTERY, "Battery", SettingGroup::Power),
            SettingDescriptor::status(keys::CHARGING, "Charging", SettingGroup::Power),
            SettingDescriptor::action(
                SAVE_ACTION,
                "Onboard memory",
                SettingGroup::Performance,
                "Save to mouse",
            )
            .with_help(
                "Store the current DPI, polling rate and timers in the mouse so they work without EmberSync.",
            ),
        ];
        let info = DeviceInfo {
            id: DeviceId::new("steelseries-aerox5", vid, pid, ""),
            name: format!("SteelSeries {name}"),
            vendor: "SteelSeries".into(),
            kind: DeviceKind::Mouse,
            driver: "steelseries-aerox5".into(),
            connection: Connection::Usb { vid, pid, interface: 3 },
            support,
            firmware: None,
            zones: vec![
                Zone::single("top", "Top"),
                Zone::single("middle", "Middle"),
                Zone::single("bottom", "Bottom"),
            ],
            capabilities: Capabilities {
                direct_lighting: true,
                battery: true,
                dpi: true,
                polling_rate: true,
                onboard_profiles: true,
                ..Default::default()
            },
            settings,
            notes: vec![
                "Current DPI/polling values cannot be read back from the mouse; EmberSync shows the values it last applied.".into(),
                "Button remapping is not implemented yet (protocol not fully verified).".into(),
            ],
        };
        Self {
            t,
            key,
            info,
            wireless,
        }
    }

    fn cmd(&mut self, bytes: &[u8]) -> Result<(), HwError> {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        out.push(0x00);
        out.extend_from_slice(bytes);
        if self.wireless {
            out[1] |= 0x40;
        }
        self.t.write(&out)?;
        Ok(())
    }
}

fn ms3(ms: u32) -> [u8; 3] {
    let b = ms.to_le_bytes();
    [b[0], b[1], b[2]]
}

impl<T: Transport> Driver for Aerox5<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        for (zone, c) in colors.iter().take(3).enumerate() {
            self.cmd(&[0x21, 0x01, zone as u8, c.r, c.g, c.b])?;
        }
        Ok(())
    }
    fn apply_setting(&mut self, key: &str, value: &SettingValue) -> Result<(), HwError> {
        validate_setting(&self.info, key, value)?;
        match (key, value) {
            (keys::DPI_STAGES, SettingValue::DpiStages(d)) => {
                let mut b = vec![0x2D, d.stages.len() as u8, d.active];
                for s in &d.stages {
                    b.push(dpi_byte(*s).ok_or(HwError::Unsupported)?);
                }
                self.cmd(&b)
            }
            (keys::POLLING_RATE, SettingValue::Int(hz)) => {
                let code = match hz {
                    1000 => 0,
                    500 => 1,
                    250 => 2,
                    _ => 3,
                };
                self.cmd(&[0x2B, code])
            }
            (keys::SLEEP_TIMER, SettingValue::Int(min)) => {
                let m = ms3(*min as u32 * 60_000);
                self.cmd(&[0x29, m[0], m[1], m[2]])
            }
            (keys::DIM_TIMER, SettingValue::Int(s)) => {
                let m = ms3(*s as u32 * 1000);
                self.cmd(&[0x23, 0x0F, 0x01, 0x00, 0x00, m[0], m[1], m[2]])
            }
            (SAVE_ACTION, SettingValue::Bool(true)) => self.cmd(&[0x11, 0x00]),
            _ => Err(HwError::Unsupported),
        }
    }
    fn read_status(&mut self) -> Result<Vec<(String, SettingValue)>, HwError> {
        self.cmd(&[0x92])?;
        let mut buf = [0u8; 64];
        for _ in 0..4 {
            let n = self.t.read_timeout(&mut buf, 200)?;
            if n < 2 {
                break;
            }
            let level = ((buf[1] & 0x7F) as i64 - 1) * 5;
            if (0..=100).contains(&level) {
                return Ok(vec![
                    (keys::BATTERY.into(), SettingValue::Int(level)),
                    (keys::CHARGING.into(), SettingValue::Bool(buf[1] & 0x80 != 0)),
                ]);
            }
        }
        Err(HwError::Protocol("no battery response".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockTransport, Sent};

    fn dev(wireless: bool) -> (MockTransport, Aerox5<MockTransport>) {
        let m = MockTransport::new();
        let d = Aerox5::open(
            m.clone(),
            "k".into(),
            0x1038,
            0x1854,
            "Aerox 5",
            SupportLevel::Experimental,
            wireless,
        );
        (m, d)
    }

    fn last(m: &MockTransport) -> Vec<u8> {
        match m.sent().last().unwrap() {
            Sent::Write(w) => w.clone(),
            _ => panic!(),
        }
    }

    #[test]
    fn dpi_table_matches_reference_points() {
        assert_eq!(dpi_byte(100), Some(0x00));
        assert_eq!(dpi_byte(400), Some(0x04));
        assert_eq!(dpi_byte(800), Some(0x09));
        assert_eq!(dpi_byte(1200), Some(0x0D));
        assert_eq!(dpi_byte(2400), Some(0x1B));
        assert_eq!(dpi_byte(3200), Some(0x26));
        assert_eq!(dpi_byte(18000), Some(0xD6));
        assert_eq!(dpi_byte(150), None);
        assert_eq!(dpi_byte(18100), None);
        assert!(
            DPI_TABLE.windows(2).all(|w| w[0] < w[1]),
            "table must be strictly increasing"
        );
    }

    #[test]
    fn dpi_packet() {
        let (m, mut d) = dev(false);
        let v = SettingValue::DpiStages(DpiStages {
            stages: vec![400, 800, 1200, 2400, 3200],
            active: 0,
        });
        d.apply_setting(keys::DPI_STAGES, &v).unwrap();
        assert_eq!(last(&m), vec![0x00, 0x2D, 5, 0, 0x04, 0x09, 0x0D, 0x1B, 0x26]);
    }

    #[test]
    fn wireless_sets_bit_0x40() {
        let (m, mut d) = dev(true);
        d.apply_setting(keys::POLLING_RATE, &SettingValue::Int(500))
            .unwrap();
        assert_eq!(last(&m), vec![0x00, 0x6B, 0x01]);
        d.set_colors(&[Rgb::new(1, 2, 3), Rgb::BLACK, Rgb::BLACK])
            .unwrap();
        assert_eq!(m.sent()[1], Sent::Write(vec![0x00, 0x61, 0x01, 0x00, 1, 2, 3]));
    }

    #[test]
    fn timers_encode_ms_le() {
        let (m, mut d) = dev(false);
        d.apply_setting(keys::SLEEP_TIMER, &SettingValue::Int(5)).unwrap();
        assert_eq!(last(&m), vec![0x00, 0x29, 0xE0, 0x93, 0x04]); // 300000 ms
        d.apply_setting(keys::DIM_TIMER, &SettingValue::Int(30)).unwrap();
        assert_eq!(
            last(&m),
            vec![0x00, 0x23, 0x0F, 0x01, 0x00, 0x00, 0x30, 0x75, 0x00]
        );
    }

    #[test]
    fn invalid_values_never_reach_device() {
        let (m, mut d) = dev(false);
        assert!(
            d.apply_setting(keys::POLLING_RATE, &SettingValue::Int(2000))
                .is_err()
        );
        assert!(
            d.apply_setting(keys::SLEEP_TIMER, &SettingValue::Int(99))
                .is_err()
        );
        assert!(d.apply_setting("made_up", &SettingValue::Int(1)).is_err());
        assert!(m.sent().is_empty());
    }

    #[test]
    fn battery_parsing() {
        let (m, mut d) = dev(false);
        m.push_read(&[0x92, 0x80 | 15]);
        let s = d.read_status().unwrap();
        assert_eq!(s[0], (keys::BATTERY.into(), SettingValue::Int(70)));
        assert_eq!(s[1], (keys::CHARGING.into(), SettingValue::Bool(true)));
        m.push_read(&[0x92, 0x7F]); // 630% -> rejected
        assert!(d.read_status().is_err());
    }
}
