//! HyperX QuadCast S microphone RGB (0951:171F and HP-branded PIDs), interface 0.
//!
//! Protocol facts (clean-room from OpenRGB `HyperXMicrophoneController` research, no code copied):
//! 65-byte HID *feature* reports, report ID 0.
//! - Colour frame: `[1]=0x81 [2..5]=top RGB  [5]=0x81 [6..9]=bottom RGB`
//! - Apply: register packet `[1]=0x04 [2]=0xF2 [8]=0x00 [9]=0x01`
//! - 15 ms between packets.
//! - The microphone falls back to its own lighting unless frames keep arriving. OpenRGB refreshes
//!   every ~50 ms; on real hardware (2026-12-06) a 1 s refresh held the colour steadily, cutting the
//!   idle cost from ~2% to ~0.05% of one CPU core.
//! - The "save to device" sequence (registers 0x53/0x23 + EOT packet) is **never sent**.

use crate::driver::{Driver, HwError};
use crate::transport::Transport;
use embersync_core::Rgb;
use embersync_core::device::*;
use std::time::Duration;

const LEN: usize = 65;
const GAP: Duration = Duration::from_millis(15);

pub struct QuadcastS<T: Transport> {
    t: T,
    key: String,
    info: DeviceInfo,
}

pub fn colour_packet(top: Rgb, bottom: Rgb) -> [u8; LEN] {
    let mut b = [0u8; LEN];
    b[1] = 0x81;
    b[2..5].copy_from_slice(&[top.r, top.g, top.b]);
    b[5] = 0x81;
    b[6..9].copy_from_slice(&[bottom.r, bottom.g, bottom.b]);
    b
}

pub fn apply_packet() -> [u8; LEN] {
    let mut b = [0u8; LEN];
    b[1] = 0x04;
    b[2] = 0xF2;
    b[8] = 0x00;
    b[9] = 0x01;
    b
}

impl<T: Transport> QuadcastS<T> {
    pub fn open(t: T, key: String, vid: u16, pid: u16, support: SupportLevel) -> Self {
        let info = DeviceInfo {
            id: DeviceId::new("hyperx-quadcast-s", vid, pid, ""),
            name: "HyperX QuadCast S".into(),
            vendor: "HyperX".into(),
            kind: DeviceKind::Microphone,
            driver: "hyperx-quadcast-s".into(),
            connection: Connection::Usb { vid, pid, interface: 0 },
            support,
            firmware: None,
            zones: vec![Zone {
                id: "mic".into(),
                name: "Microphone (top, bottom)".into(),
                shape: ZoneShape::Custom { positions: vec![[0.5, 0.25], [0.5, 0.75]] },
                led_count: 2,
                resizable: None,
            }],
            capabilities: Capabilities { direct_lighting: true, needs_keepalive: true, ..Default::default() },
            settings: vec![],
            notes: vec![
                "The microphone returns to its own lighting if it stops receiving frames, so EmberSync refreshes it continuously (a few writes per second).".into(),
                "Mute/gain are hardware controls on the microphone itself.".into(),
            ],
        };
        Self { t, key, info }
    }
}

impl<T: Transport> Driver for QuadcastS<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn keepalive(&self) -> Option<Duration> {
        Some(Duration::from_millis(1000))
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let top = colors.first().copied().unwrap_or_default();
        let bottom = colors.get(1).copied().unwrap_or(top);
        self.t.send_feature(&colour_packet(top, bottom))?;
        std::thread::sleep(GAP);
        self.t.send_feature(&apply_packet())?;
        std::thread::sleep(GAP);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{MockTransport, Sent};

    #[test]
    fn frame_then_apply() {
        let m = MockTransport::new();
        let mut d = QuadcastS::open(m.clone(), "k".into(), 0x0951, 0x171F, SupportLevel::Experimental);
        d.set_colors(&[Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)]).unwrap();
        let s = m.sent();
        let Sent::Feature(a) = &s[0] else { panic!() };
        assert_eq!(a.len(), 65);
        assert_eq!(&a[..9], &[0, 0x81, 1, 2, 3, 0x81, 4, 5, 6]);
        let Sent::Feature(b) = &s[1] else { panic!() };
        assert_eq!((b[1], b[2], b[8], b[9]), (0x04, 0xF2, 0, 1));
        // Never the save/commit registers.
        assert!(
            !s.iter()
                .any(|p| matches!(p, Sent::Feature(f) if f[1] == 0x04 && (f[2] == 0x53 || f[2] == 0x23)))
        );
        assert!(d.keepalive().is_some());
    }
}
