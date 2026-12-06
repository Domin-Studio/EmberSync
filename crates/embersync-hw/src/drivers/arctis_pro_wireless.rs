//! SteelSeries Arctis Pro Wireless base station (1038:1290, interface 0).
//!
//! Protocol facts (clean-room from HeadsetControl research, GPL-3.0; no code copied).
//! 31-byte reports (sent on Windows as report ID 0x00 + 31 bytes); first data byte is the command:
//! - status `41 AA` → read: `[0] == 0x02` offline, `0x04` online
//! - battery `40 AA` → read 1 byte, 0..=4 → 0..=100 %
//! - sidetone `39 AA <0..=9>` · inactive time `3C AA <minutes / 10>`
//! - save state `90 AA` (sent after setting changes so the base station keeps them)
//!
//! Equaliser, surround and mic processing on this headset are handled by SteelSeries' software
//! audio stack (Sonar), not by a documented device command, so they are **not** offered here.

use crate::driver::{Driver, HwError, validate_setting};
use crate::transport::Transport;
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::settings::*;

/// Report ID 0x00 + 31 data bytes (verified on Windows: without the ID byte the base station ignores us).
const PKT: usize = 32;

pub struct ArctisProWireless<T: Transport> {
    t: T,
    key: String,
    info: DeviceInfo,
}

impl<T: Transport> ArctisProWireless<T> {
    pub fn open(t: T, key: String, vid: u16, pid: u16, support: SupportLevel) -> Self {
        let info = DeviceInfo {
            id: DeviceId::new("arctis-pro-wireless", vid, pid, ""),
            name: "SteelSeries Arctis Pro Wireless".into(),
            vendor: "SteelSeries".into(),
            kind: DeviceKind::Headset,
            driver: "arctis-pro-wireless".into(),
            connection: Connection::Usb { vid, pid, interface: 0 },
            support,
            firmware: None,
            zones: vec![],
            capabilities: Capabilities { battery: true, audio: true, ..Default::default() },
            settings: vec![
                SettingDescriptor::range(keys::SIDETONE, "Sidetone", SettingGroup::Audio, 0, 9, 1, "")
                    .on_device()
                    .with_help("How much of your own voice you hear (0 = off)."),
                SettingDescriptor::range(keys::INACTIVE_TIME, "Turn off after", SettingGroup::Power, 10, 90, 10, "min")
                    .on_device(),
                SettingDescriptor::status(keys::CONNECTION_STATUS, "Headset", SettingGroup::Info),
                SettingDescriptor::status(keys::BATTERY, "Battery (active)", SettingGroup::Power),
            ],
            notes: vec![
                "EQ, surround and microphone processing are done by SteelSeries' PC software, not the headset: not available here.".into(),
                "Volume and mute are standard Windows audio controls.".into(),
            ],
        };
        Self { t, key, info }
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), HwError> {
        let mut b = [0u8; PKT];
        b[1..1 + bytes.len()].copy_from_slice(bytes);
        self.t.write(&b)?;
        Ok(())
    }

    fn query(&mut self, bytes: &[u8]) -> Result<[u8; 2], HwError> {
        self.send(bytes)?;
        let mut buf = [0u8; 64];
        let n = self.t.read_timeout(&mut buf, 500)?;
        if n == 0 {
            return Err(HwError::Protocol("no response".into()));
        }
        Ok([buf[0], buf[1]])
    }
}

impl<T: Transport> Driver for ArctisProWireless<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, _colors: &[Rgb]) -> Result<(), HwError> {
        Ok(()) // no addressable lighting
    }
    fn apply_setting(&mut self, key: &str, value: &SettingValue) -> Result<(), HwError> {
        validate_setting(&self.info, key, value)?;
        match (key, value) {
            (keys::SIDETONE, SettingValue::Int(l)) => self.send(&[0x39, 0xAA, *l as u8])?,
            (keys::INACTIVE_TIME, SettingValue::Int(m)) => self.send(&[0x3C, 0xAA, (*m / 10) as u8])?,
            _ => return Err(HwError::Unsupported),
        }
        self.send(&[0x90, 0xAA])
    }
    fn read_status(&mut self) -> Result<Vec<(String, SettingValue)>, HwError> {
        let st = self.query(&[0x41, 0xAA])?;
        let online = match st[0] {
            0x04 => true,
            0x02 => false,
            other => return Err(HwError::Protocol(format!("unknown status 0x{other:02x}"))),
        };
        let mut out = vec![(
            keys::CONNECTION_STATUS.to_string(),
            SettingValue::Text(if online { "Connected" } else { "Off / out of range" }.into()),
        )];
        if online {
            let b = self.query(&[0x40, 0xAA])?;
            if b[0] <= 4 {
                out.push((keys::BATTERY.into(), SettingValue::Int(b[0] as i64 * 25)));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockTransport, Sent};

    #[test]
    fn sidetone_then_save() {
        let m = MockTransport::new();
        let mut d =
            ArctisProWireless::open(m.clone(), "k".into(), 0x1038, 0x1290, SupportLevel::Experimental);
        d.apply_setting(keys::SIDETONE, &SettingValue::Int(4)).unwrap();
        let s = m.sent();
        let Sent::Write(a) = &s[0] else { panic!() };
        assert_eq!(a.len(), 32);
        assert_eq!(&a[..4], &[0x00, 0x39, 0xAA, 4]);
        let Sent::Write(b) = &s[1] else { panic!() };
        assert_eq!(&b[..3], &[0x00, 0x90, 0xAA]);
        assert!(d.apply_setting(keys::SIDETONE, &SettingValue::Int(10)).is_err());
    }

    #[test]
    fn status_and_battery() {
        let m = MockTransport::new();
        let mut d =
            ArctisProWireless::open(m.clone(), "k".into(), 0x1038, 0x1290, SupportLevel::Experimental);
        m.push_read(&[0x04, 0x00]);
        m.push_read(&[0x03]);
        let s = d.read_status().unwrap();
        assert_eq!(s[1], (keys::BATTERY.into(), SettingValue::Int(75)));
        m.push_read(&[0x02, 0x00]);
        let s = d.read_status().unwrap();
        assert_eq!(s.len(), 1, "offline headset: no battery reading");
    }
}
