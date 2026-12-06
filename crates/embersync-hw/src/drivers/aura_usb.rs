//! ASUS Aura USB mainboard controller (e.g. 0B05:1939 on ROG STRIX B550-F GAMING WIFI II).
//!
//! Protocol facts (clean-room implementation from public research, primarily OpenRGB's
//! `AsusAuraUSBController` — no code copied):
//! - 65-byte reports, byte 0 = 0xEC.
//! - `EC 82` → firmware: response[1] == 0x02, ASCII at [2..18].
//! - `EC B0` → config table: response[1] == 0x30, 60-byte table at [4..64].
//!   table[0x02] = ARGB headers, table[0x1B] = onboard LED count, table[0x1D] = 12V RGB headers.
//! - `EC 52 53 00 01` init ("gen1").
//! - `EC 35 <effect ch> 00 <shutdown> <mode>` sets an effect; mode 0xFF = direct (software) control.
//! - `EC 40 <direct ch | 0x80 apply on last> <offset> <count> RGB…` up to 20 LEDs per packet.
//!   Onboard LEDs use direct channel 0x04; ARGB header *n* uses direct channel *n*.
//! - Effect channels: firmware `AULA3-AR32*` → headers 0..N, onboard = N; otherwise onboard = 0 and
//!   headers start at 1 (or 0 if there are no onboard LEDs).
//! - `EC 3F 55` commits to flash — **never sent** by EmberSync (direct mode needs no persistence).

use crate::driver::{Driver, HwError, resize_zone_info};
use crate::transport::Transport;
use embersync_core::Rgb;
use embersync_core::device::*;

const REPORT: usize = 65;
const LEDS_PER_PACKET: usize = 20;
const MODE_DIRECT: u8 = 0xFF;
const MAINBOARD_DIRECT_CH: u8 = 0x04;
/// Conservative upper bound: keeps LED offsets in one byte (no overflow flag path needed).
pub const MAX_ARGB_LEDS: u16 = 240;

pub struct AuraUsb<T: Transport> {
    t: T,
    key: String,
    info: DeviceInfo,
    mb_leds: u8,
    headers: u8,
    mb_effect_ch: u8,
    argb_effect_ch0: u8,
    direct_ready: bool,
    buf: [u8; REPORT],
}

fn request<T: Transport>(t: &mut T, cmd: u8, expect: u8) -> Result<[u8; REPORT], HwError> {
    let mut out = [0u8; REPORT];
    out[0] = 0xEC;
    out[1] = cmd;
    t.write(&out)?;
    let mut inp = [0u8; REPORT];
    // Skip unrelated input reports (another app may be talking to the controller).
    for _ in 0..8 {
        let n = t.read_timeout(&mut inp, 250)?;
        if n == 0 {
            break;
        }
        if inp[0] == 0xEC && inp[1] == expect {
            return Ok(inp);
        }
    }
    Err(HwError::Protocol(format!(
        "no 0x{expect:02x} response to 0x{cmd:02x}"
    )))
}

impl<T: Transport> AuraUsb<T> {
    /// Probe the controller (read-only queries + init) and build the zone list.
    /// `header_sizes(i)` returns the user-configured LED count for ARGB header `i`.
    pub fn open(
        mut t: T,
        key: String,
        vid: u16,
        pid: u16,
        support: SupportLevel,
        header_sizes: &dyn Fn(&DeviceId, &str) -> Option<u16>,
    ) -> Result<Self, HwError> {
        let fw_resp = request(&mut t, 0x82, 0x02)?;
        let firmware: String = fw_resp[2..18]
            .iter()
            .take_while(|b| **b != 0)
            .filter(|b| b.is_ascii_graphic() || **b == b' ')
            .map(|b| *b as char)
            .collect();
        let cfg_resp = request(&mut t, 0xB0, 0x30)?;
        let table = &cfg_resp[4..64];
        let headers = table[0x02].min(8);
        let mb_leds = table[0x1B].min(32);

        let mut init = [0u8; REPORT];
        init[..5].copy_from_slice(&[0xEC, 0x52, 0x53, 0x00, 0x01]);
        t.write(&init)?;

        let (mb_effect_ch, argb_effect_ch0) = if firmware.starts_with("AULA3-AR32") {
            (headers, 0)
        } else if mb_leds > 0 {
            (0, 1)
        } else {
            (0, 0)
        };

        let id = DeviceId::new("asus-aura-usb", vid, pid, &firmware_unique(&key));
        let mut zones = Vec::new();
        if mb_leds > 0 {
            zones.push(Zone::linear("onboard", "Onboard LEDs", mb_leds as u16));
        }
        for i in 0..headers {
            let zid = format!("argb{}", i + 1);
            let leds = header_sizes(&id, &zid).unwrap_or(0).min(MAX_ARGB_LEDS);
            zones.push(Zone {
                id: zid,
                name: format!("ARGB header {}", i + 1),
                shape: ZoneShape::Linear,
                led_count: leds,
                resizable: Some((0, MAX_ARGB_LEDS)),
            });
        }
        let info = DeviceInfo {
            id,
            name: "ASUS Aura Mainboard".into(),
            vendor: "ASUS".into(),
            kind: DeviceKind::Motherboard,
            driver: "asus-aura-usb".into(),
            connection: Connection::Usb {
                vid,
                pid,
                interface: 2,
            },
            support,
            firmware: Some(firmware),
            zones,
            capabilities: Capabilities {
                direct_lighting: true,
                firmware_info: true,
                ..Default::default()
            },
            settings: vec![],
            notes: vec![
                "ARGB header LED counts cannot be detected by the controller: add the fans and strips on each header in this device's Lighting tab."
                    .into(),
                "Close Armoury Crate / other RGB software: two apps driving the controller will flicker."
                    .into(),
                "12V (non-addressable) RGB headers are not yet exposed.".into(),
            ],
        };
        Ok(Self {
            t,
            key,
            info,
            mb_leds,
            headers,
            mb_effect_ch,
            argb_effect_ch0,
            direct_ready: false,
            buf: [0; REPORT],
        })
    }

    fn enter_direct(&mut self) -> Result<(), HwError> {
        let mut chans = Vec::with_capacity(1 + self.headers as usize);
        if self.mb_leds > 0 {
            chans.push(self.mb_effect_ch);
        }
        for i in 0..self.headers {
            chans.push(self.argb_effect_ch0 + i);
        }
        for ch in chans {
            self.buf = [0; REPORT];
            self.buf[..6].copy_from_slice(&[0xEC, 0x35, ch, 0x00, 0x00, MODE_DIRECT]);
            self.t.write(&self.buf)?;
        }
        self.direct_ready = true;
        Ok(())
    }

    fn send_direct(&mut self, channel: u8, colors: &[Rgb]) -> Result<(), HwError> {
        let chunks = colors.len().div_ceil(LEDS_PER_PACKET);
        for (i, chunk) in colors.chunks(LEDS_PER_PACKET).enumerate() {
            self.buf = [0; REPORT];
            self.buf[0] = 0xEC;
            self.buf[1] = 0x40;
            self.buf[2] = channel | if i + 1 == chunks { 0x80 } else { 0 };
            self.buf[3] = (i * LEDS_PER_PACKET) as u8;
            self.buf[4] = chunk.len() as u8;
            for (j, c) in chunk.iter().enumerate() {
                self.buf[5 + j * 3..8 + j * 3].copy_from_slice(&[c.r, c.g, c.b]);
            }
            self.t.write(&self.buf)?;
        }
        Ok(())
    }
}

fn firmware_unique(key: &str) -> String {
    // The HID instance path segment is stable per USB port; use a short hash of it.
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    format!("{:08x}", h as u32)
}

impl<T: Transport> Driver for AuraUsb<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        if !self.direct_ready {
            self.enter_direct()?;
        }
        let mut off = 0;
        let zones: Vec<(String, usize)> = self
            .info
            .zones
            .iter()
            .map(|z| (z.id.clone(), z.led_count as usize))
            .collect();
        for (id, n) in zones {
            let slice = &colors[off..(off + n).min(colors.len())];
            off += n;
            if slice.is_empty() {
                continue;
            }
            let ch = if id == "onboard" {
                MAINBOARD_DIRECT_CH
            } else {
                id.trim_start_matches("argb")
                    .parse::<u8>()
                    .unwrap_or(1)
                    .saturating_sub(1)
            };
            self.send_direct(ch, slice)?;
        }
        Ok(())
    }
    fn resize_zone(&mut self, zone: &str, leds: u16) -> Result<(), HwError> {
        resize_zone_info(&mut self.info, zone, leds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockTransport, Sent};

    fn script(fw: &str, headers: u8, mb_leds: u8) -> MockTransport {
        let m = MockTransport::new();
        let mut fw_resp = [0u8; 65];
        fw_resp[0] = 0xEC;
        fw_resp[1] = 0x02;
        fw_resp[2..2 + fw.len()].copy_from_slice(fw.as_bytes());
        // Unrelated report first: must be skipped.
        m.push_read(&[0xEC, 0x99, 0, 0]);
        m.push_read(&fw_resp);
        let mut cfg = [0u8; 65];
        cfg[0] = 0xEC;
        cfg[1] = 0x30;
        cfg[4 + 0x02] = headers;
        cfg[4 + 0x1B] = mb_leds;
        m.push_read(&cfg);
        m
    }

    fn writes(m: &MockTransport) -> Vec<Vec<u8>> {
        m.sent()
            .into_iter()
            .filter_map(|s| if let Sent::Write(w) = s { Some(w) } else { None })
            .collect()
    }

    #[test]
    fn probes_and_builds_zones() {
        let m = script("AULA3-6K75-0207", 3, 2);
        let sizes = |_: &DeviceId, z: &str| if z == "argb2" { Some(30) } else { None };
        let d = AuraUsb::open(
            m.clone(),
            "k".into(),
            0x0B05,
            0x1939,
            SupportLevel::Experimental,
            &sizes,
        )
        .unwrap();
        assert_eq!(d.info.firmware.as_deref(), Some("AULA3-6K75-0207"));
        let ids: Vec<_> = d
            .info
            .zones
            .iter()
            .map(|z| (z.id.as_str(), z.led_count))
            .collect();
        assert_eq!(
            ids,
            vec![("onboard", 2), ("argb1", 0), ("argb2", 30), ("argb3", 0)]
        );
        let w = writes(&m);
        assert_eq!(&w[0][..2], &[0xEC, 0x82]);
        assert_eq!(&w[1][..2], &[0xEC, 0xB0]);
        assert_eq!(&w[2][..5], &[0xEC, 0x52, 0x53, 0x00, 0x01]);
        assert!(w.iter().all(|p| p.len() == 65));
        // Never commit to flash.
        assert!(!w.iter().any(|p| p[1] == 0x3F));
    }

    #[test]
    fn direct_frames_use_correct_channels_and_apply_bit() {
        let m = script("AULA3-6K75-0207", 1, 2);
        let sizes = |_: &DeviceId, _: &str| Some(25);
        let mut d = AuraUsb::open(
            m.clone(),
            "k".into(),
            0x0B05,
            0x1939,
            SupportLevel::Experimental,
            &sizes,
        )
        .unwrap();
        m.clear();
        let colors: Vec<Rgb> = (0..27).map(|i| Rgb::new(i as u8, 1, 2)).collect();
        d.set_colors(&colors).unwrap();
        let w = writes(&m);
        // Effect packets: onboard on ch0, header 1 on ch1 (non-AR32 firmware), mode 0xFF.
        assert_eq!(&w[0][..6], &[0xEC, 0x35, 0, 0, 0, 0xFF]);
        assert_eq!(&w[1][..6], &[0xEC, 0x35, 1, 0, 0, 0xFF]);
        // Onboard: direct channel 4, single packet with apply bit.
        assert_eq!(&w[2][..5], &[0xEC, 0x40, 0x84, 0, 2]);
        assert_eq!(&w[2][5..8], &[0, 1, 2]);
        // Header 1: 25 LEDs = 20 + 5, apply bit only on the last packet.
        assert_eq!(&w[3][..5], &[0xEC, 0x40, 0x00, 0, 20]);
        assert_eq!(&w[4][..5], &[0xEC, 0x40, 0x80, 20, 5]);
        assert_eq!(&w[4][5..8], &[22, 1, 2]);
        // Second frame: no more effect packets.
        m.clear();
        d.set_colors(&colors).unwrap();
        assert!(writes(&m).iter().all(|p| p[1] == 0x40));
    }

    #[test]
    fn ar32_firmware_channel_quirk() {
        let m = script("AULA3-AR32-0207", 2, 1);
        let mut d = AuraUsb::open(
            m.clone(),
            "k".into(),
            0x0B05,
            0x1939,
            SupportLevel::Experimental,
            &|_, _| Some(1),
        )
        .unwrap();
        m.clear();
        d.set_colors(&[Rgb::BLACK; 3]).unwrap();
        let w = writes(&m);
        assert_eq!(w[0][2], 2); // onboard effect channel = header count
        assert_eq!(w[1][2], 0);
        assert_eq!(w[2][2], 1);
    }

    #[test]
    fn missing_response_is_error_not_panic() {
        let m = MockTransport::new();
        let r = AuraUsb::open(
            m,
            "k".into(),
            0x0B05,
            0x1939,
            SupportLevel::Experimental,
            &|_, _| None,
        );
        assert!(matches!(r, Err(HwError::Protocol(_))));
    }

    #[test]
    fn resize_respects_bounds() {
        let m = script("X", 1, 0);
        let mut d = AuraUsb::open(
            m,
            "k".into(),
            0x0B05,
            0x1939,
            SupportLevel::Experimental,
            &|_, _| None,
        )
        .unwrap();
        assert!(d.resize_zone("argb1", 60).is_ok());
        assert!(d.resize_zone("argb1", MAX_ARGB_LEDS + 1).is_err());
        assert!(d.resize_zone("nope", 1).is_err());
    }
}
