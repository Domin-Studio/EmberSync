//! Razer Chroma devices (extended matrix protocol), e.g. Cynosa Lite (1532:023F).
//!
//! Protocol facts (clean-room from openrazer / OpenRGB research, no code copied):
//! 90-byte report sent as a HID feature report with report ID 0 (91 bytes total):
//! `[0] status (0x00 new)`, `[1] transaction id`, `[2..4] remaining packets (BE)`,
//! `[4] protocol type 0`, `[5] data size`, `[6] class`, `[7] command`, `[8..88] args`,
//! `[88] crc = XOR of bytes 2..88`, `[89] reserved`.
//! Response status: 0x02 ok, 0x01 busy, 0x03 failure, 0x04 timeout, 0x05 not supported.
//!
//! Commands used:
//! - firmware `00 81` (size 2), serial `00 82` (size 0x16)
//! - polling rate get `00 85` / set `00 05` (1 byte: 0x01=1000 Hz, 0x02=500 Hz, 0x08=125 Hz)
//! - brightness get `0F 84` / set `0F 04` args `[storage, led, value]`
//! - custom frame `0F 03` args `[0, 0, row, start col, stop col, RGB…]`
//! - activate custom effect `0F 02` (size 0x0C) args `[0, 0, 0x08]`
//!
//! Per-frame lighting uses NOSTORE so the keyboard's flash is never written at frame rate.

use crate::driver::{Driver, HwError, validate_setting};
use crate::transport::Transport;
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::settings::*;
use std::time::Duration;

const LEN: usize = 90;
const VARSTORE: u8 = 0x01;

pub struct Razer<T: Transport> {
    t: T,
    key: String,
    info: DeviceInfo,
    tid: u8,
    led_id: u8,
    rows: u8,
    cols: u8,
    custom_active: bool,
}

pub fn build_report(tid: u8, class: u8, cmd: u8, data_size: u8, args: &[u8]) -> [u8; LEN + 1] {
    let mut r = [0u8; LEN + 1]; // r[0] = HID report ID 0
    let p = &mut r[1..];
    p[1] = tid;
    p[5] = data_size;
    p[6] = class;
    p[7] = cmd;
    let n = args.len().min(80);
    p[8..8 + n].copy_from_slice(&args[..n]);
    p[88] = p[2..88].iter().fold(0, |a, b| a ^ b);
    r
}

impl<T: Transport> Razer<T> {
    fn transact(&mut self, class: u8, cmd: u8, size: u8, args: &[u8]) -> Result<[u8; LEN], HwError> {
        let req = build_report(self.tid, class, cmd, size, args);
        for attempt in 0..4 {
            self.t.send_feature(&req)?;
            std::thread::sleep(Duration::from_millis(if attempt == 0 { 2 } else { 10 }));
            let mut resp = [0u8; LEN + 1];
            let n = self.t.get_feature(&mut resp)?;
            if n < LEN {
                continue;
            }
            // Windows may or may not include the report-ID byte; normalise.
            let p: &[u8] = if n == LEN + 1 { &resp[1..] } else { &resp[..LEN] };
            if p[6] != class || p[7] != cmd {
                continue;
            }
            match p[0] {
                0x02 => {
                    let mut out = [0u8; LEN];
                    out.copy_from_slice(&p[..LEN]);
                    return Ok(out);
                }
                0x01 => continue, // busy
                0x05 => return Err(HwError::Unsupported),
                s => return Err(HwError::Protocol(format!("razer status 0x{s:02x}"))),
            }
        }
        Err(HwError::Protocol("no valid response".into()))
    }

    fn send_only(&mut self, class: u8, cmd: u8, size: u8, args: &[u8]) -> Result<(), HwError> {
        let req = build_report(self.tid, class, cmd, size, args);
        self.t.send_feature(&req)?;
        Ok(())
    }

    pub fn open(
        t: T,
        key: String,
        vid: u16,
        pid: u16,
        name: &str,
        kind: DeviceKind,
        support: SupportLevel,
        tid: u8,
        led_id: u8,
        rows: u8,
        cols: u8,
    ) -> Result<Self, HwError> {
        let mut d = Self {
            t,
            key: key.clone(),
            info: DeviceInfo {
                id: DeviceId::new("razer", vid, pid, ""),
                name: format!("Razer {name}"),
                vendor: "Razer".into(),
                kind,
                driver: "razer".into(),
                connection: Connection::Usb {
                    vid,
                    pid,
                    interface: 0,
                },
                support,
                firmware: None,
                zones: vec![],
                capabilities: Capabilities {
                    direct_lighting: true,
                    polling_rate: true,
                    firmware_info: true,
                    ..Default::default()
                },
                settings: vec![],
                notes: vec!["Razer Synapse can override lighting while it is running.".into()],
            },
            tid,
            led_id,
            rows,
            cols,
            custom_active: false,
        };
        // Probe: firmware query is read-only and proves we found the control interface.
        let fw = d.transact(0x00, 0x81, 0x02, &[])?;
        d.info.firmware = Some(format!("v{}.{}", fw[8], fw[9]));
        if let Ok(serial) = d.transact(0x00, 0x82, 0x16, &[]) {
            let s: String = serial[8..8 + 0x16]
                .iter()
                .take_while(|b| **b != 0)
                .filter(|b| b.is_ascii_alphanumeric())
                .map(|b| *b as char)
                .collect();
            if !s.is_empty() {
                d.info.id = DeviceId::new("razer", vid, pid, &s);
            }
        }
        d.info.zones = if rows == 1 && cols == 1 {
            vec![Zone::single("backlight", "Backlight")]
        } else {
            vec![Zone {
                id: "keys".into(),
                name: "Keys".into(),
                shape: ZoneShape::Matrix {
                    width: cols as u16,
                    height: rows as u16,
                    map: (0..rows as u16 * cols as u16).map(Some).collect(),
                },
                led_count: rows as u16 * cols as u16,
                resizable: None,
            }]
        };
        let polling_supported = d.transact(0x00, 0x85, 0x01, &[]).is_ok();
        d.info.capabilities.polling_rate = polling_supported;
        d.info.settings = vec![
            SettingDescriptor::choice(
                keys::POLLING_RATE,
                "Polling rate",
                SettingGroup::Performance,
                &[(1000, "1000 Hz"), (500, "500 Hz"), (125, "125 Hz")],
            )
            .readable()
            .on_device(),
            SettingDescriptor::range(
                keys::BRIGHTNESS,
                "Hardware brightness",
                SettingGroup::Lighting,
                0,
                100,
                1,
                "%",
            )
            .readable()
            .on_device()
            .with_help("Brightness stored in the keyboard; EmberSync's global brightness is applied on top."),
        ];
        if !polling_supported {
            d.info.settings.retain(|s| s.key != keys::POLLING_RATE);
        }
        Ok(d)
    }
}

impl<T: Transport> Driver for Razer<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let cols = self.cols as usize;
        for row in 0..self.rows as usize {
            let mut args = [0u8; 80];
            args[2] = row as u8;
            args[3] = 0;
            args[4] = (cols - 1) as u8;
            for c in 0..cols {
                let col = colors.get(row * cols + c).copied().unwrap_or_default();
                args[5 + c * 3..8 + c * 3].copy_from_slice(&[col.r, col.g, col.b]);
            }
            let size = (5 + cols * 3) as u8;
            self.send_only(0x0F, 0x03, size, &args[..size as usize])?;
        }
        if !self.custom_active {
            self.send_only(0x0F, 0x02, 0x0C, &[0x00, 0x00, 0x08])?;
            self.custom_active = true;
        }
        Ok(())
    }
    fn apply_setting(&mut self, key: &str, value: &SettingValue) -> Result<(), HwError> {
        validate_setting(&self.info, key, value)?;
        match (key, value) {
            (keys::POLLING_RATE, SettingValue::Int(hz)) => {
                let code = match hz {
                    1000 => 0x01,
                    500 => 0x02,
                    _ => 0x08,
                };
                self.transact(0x00, 0x05, 0x01, &[code]).map(|_| ())
            }
            (keys::BRIGHTNESS, SettingValue::Int(pct)) => {
                let v = (*pct as u32 * 255 / 100) as u8;
                self.transact(0x0F, 0x04, 0x03, &[VARSTORE, self.led_id, v])
                    .map(|_| ())
            }
            _ => Err(HwError::Unsupported),
        }
    }
    fn read_status(&mut self) -> Result<Vec<(String, SettingValue)>, HwError> {
        let mut out = Vec::new();
        if let Ok(r) = self.transact(0x00, 0x85, 0x01, &[]) {
            let hz = match r[8] {
                0x01 => 1000,
                0x02 => 500,
                0x08 => 125,
                _ => 0,
            };
            if hz > 0 {
                out.push((keys::POLLING_RATE.to_string(), SettingValue::Int(hz)));
            }
        }
        if let Ok(r) = self.transact(0x0F, 0x84, 0x03, &[VARSTORE, self.led_id, 0]) {
            out.push((
                keys::BRIGHTNESS.to_string(),
                SettingValue::Int((r[10] as i64 * 100 + 127) / 255),
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockTransport, Sent};

    fn ok_resp(class: u8, cmd: u8, args: &[u8]) -> Vec<u8> {
        let mut r = build_report(0x3F, class, cmd, 0, args).to_vec();
        r[1] = 0x02; // status ok
        r
    }

    fn open(m: &MockTransport) -> Razer<MockTransport> {
        m.push_feature(&ok_resp(0x00, 0x81, &[1, 4]));
        m.push_feature(&ok_resp(0x00, 0x82, b"PM1234567890"));
        m.push_feature(&ok_resp(0x00, 0x85, &[0x01]));
        Razer::open(
            m.clone(),
            "k".into(),
            0x1532,
            0x023F,
            "Cynosa Lite",
            DeviceKind::Keyboard,
            SupportLevel::Experimental,
            0x3F,
            0x05,
            1,
            1,
        )
        .unwrap()
    }

    #[test]
    fn report_layout_and_crc() {
        let r = build_report(
            0x3F,
            0x0F,
            0x02,
            0x09,
            &[0x01, 0x05, 0x01, 0, 0, 0x01, 0xFF, 0, 0],
        );
        assert_eq!(r.len(), 91);
        assert_eq!(r[0], 0); // report id
        let p = &r[1..];
        assert_eq!(p[1], 0x3F);
        assert_eq!((p[5], p[6], p[7]), (0x09, 0x0F, 0x02));
        let crc = p[2..88].iter().fold(0u8, |a, b| a ^ b);
        assert_eq!(p[88], crc);
        assert_eq!(p[89], 0);
    }

    #[test]
    fn probe_reads_firmware_and_serial() {
        let m = MockTransport::new();
        let d = open(&m);
        assert_eq!(d.info.firmware.as_deref(), Some("v1.4"));
        assert!(d.info.id.as_str().ends_with("PM1234567890"));
        assert_eq!(d.info.led_count(), 1);
    }

    #[test]
    fn frames_use_nostore_custom_frame() {
        let m = MockTransport::new();
        let mut d = open(&m);
        m.clear();
        d.set_colors(&[Rgb::new(10, 20, 30)]).unwrap();
        let s = m.sent();
        let Sent::Feature(f) = &s[0] else { panic!() };
        assert_eq!((f[1 + 6], f[1 + 7]), (0x0F, 0x03));
        assert_eq!(&f[1 + 8..1 + 16], &[0, 0, 0, 0, 0, 10, 20, 30]);
        let Sent::Feature(a) = &s[1] else { panic!() };
        assert_eq!((a[1 + 6], a[1 + 7], a[1 + 10]), (0x0F, 0x02, 0x08));
        assert_eq!(a[1 + 8], 0x00, "custom effect must use NOSTORE");
        m.clear();
        d.set_colors(&[Rgb::BLACK]).unwrap();
        assert_eq!(m.sent().len(), 1, "activation only once");
    }

    #[test]
    fn polling_rate_validated_before_io() {
        let m = MockTransport::new();
        let mut d = open(&m);
        m.clear();
        assert!(
            d.apply_setting(keys::POLLING_RATE, &SettingValue::Int(250))
                .is_err()
        );
        assert!(m.sent().is_empty());
        m.push_feature(&ok_resp(0x00, 0x05, &[0x02]));
        d.apply_setting(keys::POLLING_RATE, &SettingValue::Int(500))
            .unwrap();
        let Sent::Feature(f) = &m.sent()[0] else { panic!() };
        assert_eq!(f[1 + 8], 0x02);
    }

    #[test]
    fn not_supported_status_maps_to_unsupported() {
        let m = MockTransport::new();
        let mut d = open(&m);
        let mut r = ok_resp(0x00, 0x05, &[]);
        r[1] = 0x05;
        m.push_feature(&r);
        assert_eq!(
            d.apply_setting(keys::POLLING_RATE, &SettingValue::Int(1000)),
            Err(HwError::Unsupported)
        );
    }
}
