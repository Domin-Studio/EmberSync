//! Network LED controllers speaking DDP (Distributed Display Protocol), e.g. WLED (UDP port 4048).
//!
//! Header (10 bytes): `[0] flags` (0x40 = version 1, 0x01 = PUSH on the last packet),
//! `[1] sequence (1..=15)`, `[2] data type` (0x01 = RGB, 8 bit — WLED ignores), `[3] destination` (0x01),
//! `[4..8] byte offset (BE u32)`, `[8..10] payload length (BE u16)`. Max 480 RGB LEDs per packet.
//! WLED leaves realtime mode after ~2.5 s without data, so frames are refreshed every second.

use crate::driver::{Driver, HwError};
use crate::transport::TransportError;
use embersync_core::Rgb;
use embersync_core::device::*;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::Duration;

const MAX_LEDS_PER_PACKET: usize = 480;

pub struct DdpDevice {
    sock: UdpSocket,
    key: String,
    info: DeviceInfo,
    seq: u8,
    buf: Vec<u8>,
}

/// Build all DDP packets for one frame (pure, for tests).
pub fn build_packets(colors: &[Rgb], seq: u8, out: &mut Vec<Vec<u8>>) {
    out.clear();
    let chunks = colors.len().div_ceil(MAX_LEDS_PER_PACKET).max(1);
    for (i, chunk) in colors.chunks(MAX_LEDS_PER_PACKET).enumerate() {
        let mut p = Vec::with_capacity(10 + chunk.len() * 3);
        let push = if i + 1 == chunks { 0x01 } else { 0x00 };
        let offset = (i * MAX_LEDS_PER_PACKET * 3) as u32;
        let len = (chunk.len() * 3) as u16;
        p.extend_from_slice(&[0x40 | push, seq & 0x0F, 0x01, 0x01]);
        p.extend_from_slice(&offset.to_be_bytes());
        p.extend_from_slice(&len.to_be_bytes());
        for c in chunk {
            p.extend_from_slice(&[c.r, c.g, c.b]);
        }
        out.push(p);
    }
}

impl DdpDevice {
    pub fn open(name: &str, address: &str, leds: u16) -> Result<Self, HwError> {
        let addr = if address.contains(':') {
            address.to_string()
        } else {
            format!("{address}:4048")
        };
        let target = addr
            .to_socket_addrs()
            .map_err(|e| HwError::Transport(TransportError::Io(e.to_string())))?
            .next()
            .ok_or_else(|| HwError::Transport(TransportError::Io("address did not resolve".into())))?;
        let sock = UdpSocket::bind(("0.0.0.0", 0))
            .map_err(|e| HwError::Transport(TransportError::Io(e.to_string())))?;
        sock.connect(target)
            .map_err(|e| HwError::Transport(TransportError::Io(e.to_string())))?;
        let mut zone = Zone::linear("strip", "LEDs", leds);
        zone.resizable = Some((1, 4096));
        let info = DeviceInfo {
            id: DeviceId(format!("ddp:{addr}")),
            name: name.into(),
            vendor: "WLED / DDP".into(),
            kind: DeviceKind::LedStrip,
            driver: "ddp".into(),
            connection: Connection::Network {
                address: addr.clone(),
            },
            support: SupportLevel::Experimental,
            firmware: None,
            zones: vec![zone],
            capabilities: Capabilities {
                direct_lighting: true,
                needs_keepalive: true,
                ..Default::default()
            },
            settings: vec![],
            notes: vec!["Uses your local network (UDP 4048). Nothing is sent anywhere else.".into()],
        };
        Ok(Self {
            sock,
            key: format!("ddp:{addr}"),
            info,
            seq: 1,
            buf: Vec::new(),
        })
    }
}

impl Driver for DdpDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn keepalive(&self) -> Option<Duration> {
        Some(Duration::from_secs(1))
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let mut packets = Vec::new();
        build_packets(colors, self.seq, &mut packets);
        self.seq = if self.seq >= 15 { 1 } else { self.seq + 1 };
        for p in &packets {
            self.buf.clear();
            self.buf.extend_from_slice(p);
            // UDP is fire-and-forget; an unreachable host is not fatal for the engine.
            let _ = self.sock.send(&self.buf);
        }
        Ok(())
    }
    fn resize_zone(&mut self, zone: &str, leds: u16) -> Result<(), HwError> {
        crate::driver::resize_zone_info(&mut self.info, zone, leds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_chunking() {
        let colors = vec![Rgb::new(1, 2, 3); 500];
        let mut out = Vec::new();
        build_packets(&colors, 3, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(&out[0][..10], &[0x40, 3, 1, 1, 0, 0, 0, 0, 0x05, 0xA0]); // 1440 bytes, no push
        assert_eq!(&out[1][..10], &[0x41, 3, 1, 1, 0, 0, 0x05, 0xA0, 0, 60]); // offset 1440, 60 bytes, push
        assert_eq!(&out[1][10..13], &[1, 2, 3]);
    }

    #[test]
    fn sends_real_udp_to_local_listener() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let addr = rx.local_addr().unwrap().to_string();
        let mut d = DdpDevice::open("t", &addr, 3).unwrap();
        d.set_colors(&[Rgb::new(9, 8, 7); 3]).unwrap();
        let mut buf = [0u8; 64];
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(n, 19);
        assert_eq!(buf[0], 0x41);
        assert_eq!(&buf[10..13], &[9, 8, 7]);
    }
}
