//! Crucial Ballistix RGB DDR4 (Micron controller on the memory SMBus).
//!
//! Protocol facts (clean-room from OpenRGB `CrucialController` research, no code copied):
//! - Candidate addresses: 0x39–0x3C and 0x20–0x23.
//! - **Read-only identification**: a "receive byte" must succeed, then SMBus registers 0xA0–0xAF
//!   must read back 0x00–0x0F in order. Only addresses passing this get write access.
//! - Extended registers: set pointer = write word to command 0x00 (address byte-swapped);
//!   read = read byte from command 0x81; write = write byte to command 0x01; block write = command 0x03.
//! - Confirmation: 16 bytes at 0x1025 (or 0x1030) start with "Micron". Version string at 0x1000.
//! - Direct colour: 8 LEDs per stick as three 8-byte planes: red at 0x8300, green at 0x8340,
//!   blue at 0x8380. Before direct writes the stick is put in static mode
//!   (0x820F = 0xCF, 0x82EE = 0, 0x82EF = speed, 0x82F0 = 0x84).
//! - OpenRGB's address-remap writes to device 0x27 are **not** performed: EmberSync only drives
//!   controllers already present at their default addresses.
//! - There is no save-to-EEPROM register in this protocol.

use crate::driver::{Driver, HwError};
use crate::smbus::{GuardedSmbus, Smbus, SmbusError};
use crate::transport::TransportError;
use embersync_core::Rgb;
use embersync_core::device::*;
use std::sync::{Arc, Mutex};

pub const CANDIDATES: [u8; 8] = [0x39, 0x3A, 0x3B, 0x3C, 0x20, 0x21, 0x22, 0x23];
pub const LEDS: usize = 8;

const REG_VERSION: u16 = 0x1000;
const REG_MICRON_1: u16 = 0x1025;
const REG_MICRON_2: u16 = 0x1030;
const REG_MODE: u16 = 0x820F;
const REG_P1: u16 = 0x82EE;
const REG_P2: u16 = 0x82EF;
const REG_COMMIT: u16 = 0x82F0;
const MODE_STATIC: u8 = 0xCF;
const COMMIT_MODE: u8 = 0x84;
const PLANE_R: u16 = 0x8300;
const PLANE_G: u16 = 0x8340;
const PLANE_B: u16 = 0x8380;

impl From<SmbusError> for HwError {
    fn from(e: SmbusError) -> Self {
        match e {
            SmbusError::NoDevice(_) => HwError::Transport(TransportError::Disconnected),
            other => HwError::Protocol(other.to_string()),
        }
    }
}

/// Step 1 (reads only): which candidate addresses carry the Micron register signature.
pub fn identify<B: Smbus>(bus: &mut B) -> Vec<u8> {
    let mut found = Vec::new();
    for a in CANDIDATES {
        if bus.read_byte(a).is_ok() && (0..16u8).all(|i| bus.read_byte_data(a, 0xA0 + i) == Ok(i)) {
            found.push(a);
        }
    }
    found
}

fn set_pointer<B: Smbus>(bus: &mut B, addr: u8, reg: u16) -> Result<(), SmbusError> {
    bus.write_word_data(addr, 0x00, reg.swap_bytes())
}

fn read_reg<B: Smbus>(bus: &mut B, addr: u8, reg: u16) -> Result<u8, SmbusError> {
    set_pointer(bus, addr, reg)?;
    bus.read_byte_data(addr, 0x81)
}

fn write_reg<B: Smbus>(bus: &mut B, addr: u8, reg: u16, v: u8) -> Result<(), SmbusError> {
    set_pointer(bus, addr, reg)?;
    bus.write_byte_data(addr, 0x01, v)
}

fn write_block<B: Smbus>(bus: &mut B, addr: u8, reg: u16, data: &[u8]) -> Result<(), SmbusError> {
    set_pointer(bus, addr, reg)?;
    if bus.write_block_data(addr, 0x03, data).is_ok() {
        return Ok(());
    }
    // Fallback: byte writes.
    for (i, b) in data.iter().enumerate() {
        write_reg(bus, addr, reg + i as u16, *b)?;
    }
    Ok(())
}

fn read_string<B: Smbus>(bus: &mut B, addr: u8, reg: u16) -> Result<String, SmbusError> {
    let mut s = String::new();
    for i in 0..16 {
        let b = read_reg(bus, addr, reg + i)?;
        if b == 0 {
            break;
        }
        if b.is_ascii_graphic() || b == b' ' {
            s.push(b as char);
        }
    }
    Ok(s)
}

/// Step 2 (pointer writes to an identified controller only): confirm "Micron" and read version.
pub fn confirm<B: Smbus>(bus: &mut GuardedSmbus<B>, addr: u8) -> Result<String, SmbusError> {
    bus.allow_writes(addr);
    let ok = read_string(bus, addr, REG_MICRON_1)?.starts_with("Micron")
        || read_string(bus, addr, REG_MICRON_2)?.starts_with("Micron");
    if !ok {
        return Err(SmbusError::Driver(format!(
            "0x{addr:02X} is not a Micron controller"
        )));
    }
    read_string(bus, addr, REG_VERSION)
}

/// One RAM stick. All sticks share one bus (protected by a mutex).
pub struct CrucialStick<B: Smbus> {
    bus: Arc<Mutex<GuardedSmbus<B>>>,
    addr: u8,
    key: String,
    info: DeviceInfo,
    direct_ready: bool,
    /// Last planes written; unchanged planes are skipped (each costs ~2 ms of SMBus time).
    sent: [Option<[u8; LEDS]>; 3],
}

impl<B: Smbus> CrucialStick<B> {
    pub fn new(
        bus: Arc<Mutex<GuardedSmbus<B>>>,
        addr: u8,
        slot: usize,
        version: String,
        support: SupportLevel,
    ) -> Self {
        let info = DeviceInfo {
            id: DeviceId(format!("crucial-ballistix:smbus:{addr:02x}")),
            name: format!("Crucial Ballistix RGB (stick {})", slot + 1),
            vendor: "Crucial".into(),
            kind: DeviceKind::Memory,
            driver: "crucial-ballistix".into(),
            connection: Connection::Usb { vid: 0, pid: addr as u16, interface: -1 },
            support,
            firmware: (!version.is_empty()).then_some(version),
            zones: vec![Zone::linear("leds", "LEDs", LEDS as u16)],
            capabilities: Capabilities { direct_lighting: true, firmware_info: true, ..Default::default() },
            settings: vec![],
            notes: vec![
                "Accessed through the PawnIO driver (SMBus). EmberSync never writes to the memory's SPD chip.".into(),
                "Close other RGB software that uses SMBus while EmberSync controls the RAM.".into(),
            ],
        };
        Self {
            bus,
            addr,
            key: format!("smbus:{addr:02x}"),
            info,
            direct_ready: false,
            sent: [None; 3],
        }
    }
}

impl<B: Smbus> Driver for CrucialStick<B> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let mut bus = self
            .bus
            .lock()
            .map_err(|_| HwError::Protocol("SMBus lock poisoned".into()))?;
        let a = self.addr;
        if !self.direct_ready {
            write_reg(&mut *bus, a, REG_MODE, MODE_STATIC)?;
            write_reg(&mut *bus, a, REG_P1, 0x00)?;
            write_reg(&mut *bus, a, REG_P2, 0x10)?;
            write_reg(&mut *bus, a, REG_COMMIT, COMMIT_MODE)?;
            self.direct_ready = true;
            self.sent = [None; 3];
        }
        let mut planes = [[0u8; LEDS]; 3];
        for (i, c) in colors.iter().take(LEDS).enumerate() {
            planes[0][i] = c.r;
            planes[1][i] = c.g;
            planes[2][i] = c.b;
        }
        for (i, reg) in [PLANE_R, PLANE_G, PLANE_B].into_iter().enumerate() {
            if self.sent[i] != Some(planes[i]) {
                // Forget the cache first so a failed write is retried next frame.
                self.sent[i] = None;
                write_block(&mut *bus, a, reg, &planes[i])?;
                self.sent[i] = Some(planes[i]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smbus::MockSmbus;

    fn ballistix(m: &mut MockSmbus, addr: u8) {
        m.add_device(addr);
        for i in 0..16u8 {
            m.cmd_regs.get_mut(&addr).unwrap().insert(0xA0 + i, i);
        }
        let ext = m.ext_regs.get_mut(&addr).unwrap();
        for (i, b) in b"Micron".iter().enumerate() {
            ext.insert(REG_MICRON_1 + i as u16, *b);
        }
        for (i, b) in b"BLS1.0".iter().enumerate() {
            ext.insert(REG_VERSION + i as u16, *b);
        }
    }

    #[test]
    fn identification_is_read_only_and_strict() {
        let mut m = MockSmbus::default();
        ballistix(&mut m, 0x20);
        ballistix(&mut m, 0x21);
        m.add_device(0x22); // something else at a candidate address: no signature
        m.add_device(0x50); // SPD
        let found = identify(&mut m);
        assert_eq!(found, vec![0x20, 0x21]);
        assert!(m.writes.is_empty(), "identification must not write");
    }

    #[test]
    fn confirm_and_drive_writes_only_identified_controller() {
        let mut m = MockSmbus::default();
        ballistix(&mut m, 0x20);
        m.add_device(0x50);
        let found = identify(&mut m);
        let bus = Arc::new(Mutex::new(GuardedSmbus::new(m)));
        let ver = confirm(&mut bus.lock().unwrap(), found[0]).unwrap();
        assert_eq!(ver, "BLS1.0");
        let mut stick = CrucialStick::new(bus.clone(), 0x20, 0, ver, SupportLevel::Experimental);
        let colors: Vec<Rgb> = (0..8).map(|i| Rgb::new(i, 10 + i, 20 + i)).collect();
        stick.set_colors(&colors).unwrap();
        let g = bus.lock().unwrap();
        // Mode set to static once, then three planes.
        assert!(
            g.inner_writes().iter().all(|(a, _, _)| *a == 0x20),
            "never touches other addresses"
        );
        let blocks: Vec<&Vec<u8>> = g
            .inner_writes()
            .iter()
            .filter(|(_, c, _)| *c == 0x03)
            .map(|(_, _, d)| d)
            .collect();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0], &vec![0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(blocks[2], &vec![20, 21, 22, 23, 24, 25, 26, 27]);
        drop(g);

        // Same frame again: nothing sent. Only red changes: only the red plane is sent.
        let block_count = |bus: &Arc<Mutex<GuardedSmbus<MockSmbus>>>| {
            bus.lock()
                .unwrap()
                .inner_writes()
                .iter()
                .filter(|(_, c, _)| *c == 0x03)
                .count()
        };
        stick.set_colors(&colors).unwrap();
        assert_eq!(block_count(&bus), 3);
        let redder: Vec<Rgb> = colors.iter().map(|c| Rgb::new(255, c.g, c.b)).collect();
        stick.set_colors(&redder).unwrap();
        assert_eq!(block_count(&bus), 4);
        let last = bus.lock().unwrap().inner_writes().last().unwrap().2.clone();
        assert_eq!(last, vec![255; 8]);
    }

    #[test]
    fn non_micron_is_rejected() {
        let mut m = MockSmbus::default();
        m.add_device(0x39);
        for i in 0..16u8 {
            m.cmd_regs.get_mut(&0x39).unwrap().insert(0xA0 + i, i);
        }
        let mut g = GuardedSmbus::new(m);
        assert!(confirm(&mut g, 0x39).is_err());
    }
}
