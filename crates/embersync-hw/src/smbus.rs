//! SMBus access abstraction (RAM / motherboard RGB controllers).
//!
//! Real access needs a kernel driver; EmberSync uses the signed PawnIO driver (see `pawnio.rs`).
//! Everything above the trait is pure logic and tested against [`MockSmbus`].
//!
//! Safety rules enforced by [`GuardedSmbus`] for *every* backend:
//! - SPD EEPROM addresses 0x50–0x57 (and the SPD page/temp addresses 0x18–0x1F, 0x30–0x37,
//!   0x36/0x37 page select) can never be written.
//! - Writes are only allowed to addresses that a driver has positively identified.

use std::collections::{BTreeMap, HashSet};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum SmbusError {
    #[error("no device acknowledged address 0x{0:02X}")]
    NoDevice(u8),
    #[error("SMBus driver error: {0}")]
    Driver(String),
    #[error("refused: write to address 0x{0:02X} is not allowed")]
    WriteRefused(u8),
}

pub trait Smbus: Send {
    /// SMBus "receive byte" (no command). Used only to test for presence.
    fn read_byte(&mut self, addr: u8) -> Result<u8, SmbusError>;
    fn read_byte_data(&mut self, addr: u8, cmd: u8) -> Result<u8, SmbusError>;
    fn write_byte_data(&mut self, addr: u8, cmd: u8, value: u8) -> Result<(), SmbusError>;
    fn write_word_data(&mut self, addr: u8, cmd: u8, value: u16) -> Result<(), SmbusError>;
    fn write_block_data(&mut self, addr: u8, cmd: u8, data: &[u8]) -> Result<(), SmbusError>;
}

/// Addresses that must never be written: SPD EEPROMs, SPD page select, DIMM temperature sensors.
pub fn protected(addr: u8) -> bool {
    matches!(addr, 0x18..=0x1F | 0x30..=0x37 | 0x50..=0x57)
}

/// Wraps a backend and enforces the write allow-list.
pub struct GuardedSmbus<B: Smbus> {
    inner: B,
    writable: HashSet<u8>,
}

impl<B: Smbus> GuardedSmbus<B> {
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            writable: HashSet::new(),
        }
    }
    /// Allow writes to `addr` (call only after positive identification).
    pub fn allow_writes(&mut self, addr: u8) {
        if !protected(addr) {
            self.writable.insert(addr);
        }
    }
    fn check(&self, addr: u8) -> Result<(), SmbusError> {
        if protected(addr) || !self.writable.contains(&addr) {
            Err(SmbusError::WriteRefused(addr))
        } else {
            Ok(())
        }
    }
}

impl<B: Smbus> Smbus for GuardedSmbus<B> {
    fn read_byte(&mut self, addr: u8) -> Result<u8, SmbusError> {
        self.inner.read_byte(addr)
    }
    fn read_byte_data(&mut self, addr: u8, cmd: u8) -> Result<u8, SmbusError> {
        self.inner.read_byte_data(addr, cmd)
    }
    fn write_byte_data(&mut self, addr: u8, cmd: u8, value: u8) -> Result<(), SmbusError> {
        self.check(addr)?;
        self.inner.write_byte_data(addr, cmd, value)
    }
    fn write_word_data(&mut self, addr: u8, cmd: u8, value: u16) -> Result<(), SmbusError> {
        self.check(addr)?;
        self.inner.write_word_data(addr, cmd, value)
    }
    fn write_block_data(&mut self, addr: u8, cmd: u8, data: &[u8]) -> Result<(), SmbusError> {
        self.check(addr)?;
        self.inner.write_block_data(addr, cmd, data)
    }
}

/// Simulated SMBus with register-addressed devices, for tests.
#[derive(Default)]
pub struct MockSmbus {
    /// addr -> SMBus command registers (read_byte_data)
    pub cmd_regs: BTreeMap<u8, BTreeMap<u8, u8>>,
    /// addr -> 16-bit "internal" register space (Micron/ENE style pointer access)
    pub ext_regs: BTreeMap<u8, BTreeMap<u16, u8>>,
    pointer: BTreeMap<u8, u16>,
    pub writes: Vec<(u8, u8, Vec<u8>)>,
}

impl MockSmbus {
    pub fn add_device(&mut self, addr: u8) {
        self.cmd_regs.entry(addr).or_default();
        self.ext_regs.entry(addr).or_default();
    }
}

impl Smbus for MockSmbus {
    fn read_byte(&mut self, addr: u8) -> Result<u8, SmbusError> {
        self.cmd_regs
            .get(&addr)
            .map(|_| 0)
            .ok_or(SmbusError::NoDevice(addr))
    }
    fn read_byte_data(&mut self, addr: u8, cmd: u8) -> Result<u8, SmbusError> {
        let regs = self.cmd_regs.get(&addr).ok_or(SmbusError::NoDevice(addr))?;
        if cmd == 0x81 {
            // Pointer-indirect read of the extended register space.
            let p = *self.pointer.get(&addr).unwrap_or(&0);
            return Ok(*self.ext_regs.get(&addr).and_then(|m| m.get(&p)).unwrap_or(&0));
        }
        Ok(*regs.get(&cmd).unwrap_or(&0))
    }
    fn write_byte_data(&mut self, addr: u8, cmd: u8, value: u8) -> Result<(), SmbusError> {
        self.cmd_regs.get(&addr).ok_or(SmbusError::NoDevice(addr))?;
        self.writes.push((addr, cmd, vec![value]));
        if cmd == 0x01 {
            let p = *self.pointer.get(&addr).unwrap_or(&0);
            self.ext_regs.entry(addr).or_default().insert(p, value);
        }
        Ok(())
    }
    fn write_word_data(&mut self, addr: u8, cmd: u8, value: u16) -> Result<(), SmbusError> {
        self.cmd_regs.get(&addr).ok_or(SmbusError::NoDevice(addr))?;
        self.writes.push((addr, cmd, value.to_le_bytes().to_vec()));
        if cmd == 0x00 {
            // Register pointer is sent byte-swapped.
            self.pointer.insert(addr, value.swap_bytes());
        }
        Ok(())
    }
    fn write_block_data(&mut self, addr: u8, cmd: u8, data: &[u8]) -> Result<(), SmbusError> {
        self.cmd_regs.get(&addr).ok_or(SmbusError::NoDevice(addr))?;
        self.writes.push((addr, cmd, data.to_vec()));
        if cmd == 0x03 {
            let p = *self.pointer.get(&addr).unwrap_or(&0);
            let m = self.ext_regs.entry(addr).or_default();
            for (i, b) in data.iter().enumerate() {
                m.insert(p + i as u16, *b);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl GuardedSmbus<MockSmbus> {
    pub fn inner_writes(&self) -> &Vec<(u8, u8, Vec<u8>)> {
        &self.inner.writes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spd_and_unidentified_addresses_are_never_writable() {
        let mut m = MockSmbus::default();
        for a in [0x50, 0x20] {
            m.add_device(a);
        }
        let mut g = GuardedSmbus::new(m);
        g.allow_writes(0x50); // ignored: protected
        assert_eq!(g.write_byte_data(0x50, 0, 1), Err(SmbusError::WriteRefused(0x50)));
        assert_eq!(g.write_byte_data(0x20, 0, 1), Err(SmbusError::WriteRefused(0x20)));
        g.allow_writes(0x20);
        assert!(g.write_byte_data(0x20, 0, 1).is_ok());
        assert!(g.read_byte_data(0x50, 0).is_ok(), "reads stay allowed");
    }
}
