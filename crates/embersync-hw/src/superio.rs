//! Motherboard monitoring (fan speeds, temperatures) and owner-approved fan control for Nuvoton
//! NCT679x Super I/O chips.
//!
//! Access goes through PawnIO's signed `LpcIO` module, which itself only allows the Super I/O
//! index/data ports, the chip's own I/O blocks and never PCI configuration ports. On top of that,
//! [`Guarded`] lets through **only**:
//!
//! - the standard config-mode enter/exit bytes (`0x87 0x87` / `0xAA`) on the Super I/O index port;
//! - selecting the hardware-monitor logical device (config register `0x07`);
//! - the hardware monitor's index register and its bank-select register (`0x4E`, banks 0..=15 or
//!   `0x80`, the vendor-ID high-byte select).
//!
//! - fan control: a fan's mode register (0 = manual, or its saved BIOS value) and duty register (at
//!   least [`min_duty_pct`], or its saved BIOS value), and only after that fan's BIOS bytes were
//!   saved, so [`restore_fan`] can always hand it back.
//!
//! Nothing else can be written: no clearing of BIOS locks, no other registers.
//! Register map from LibreHardwareMonitor (`Nct677X.cs`) and Linux (`nct6775-core.c`).

use crate::smbus::SmbusError;
use embersync_core::ipc::{FanReading, HwSensors, TempReading};

/// Raw ISA/LPC access (implemented by `pawnio::PawnIoLpc`, and by a simulated chip in tests).
pub trait IsaBus {
    /// Pick the Super I/O at 0x2E (slot 0) or 0x4E (slot 1).
    fn select_slot(&mut self, slot: u8) -> Result<(), SmbusError>;
    /// Let the driver learn the chip's I/O blocks (must be in config mode with a valid chip ID).
    fn find_bars(&mut self) -> Result<(), SmbusError>;
    fn port_in(&mut self, port: u16) -> Result<u8, SmbusError>;
    fn port_out(&mut self, port: u16, value: u8) -> Result<(), SmbusError>;
    fn sio_in(&mut self, reg: u8) -> Result<u8, SmbusError>;
    fn sio_out(&mut self, reg: u8, value: u8) -> Result<(), SmbusError>;
    /// Take / release the system-wide ISA bus mutex shared with other monitoring tools.
    fn lock(&mut self) -> Result<(), SmbusError>;
    fn unlock(&mut self);
}

const SIO_PORTS: [u16; 2] = [0x2E, 0x4E];
const CHIP_ID: u8 = 0x20;
const CHIP_REV: u8 = 0x21;
const LDN_SELECT: u8 = 0x07;
const HWM_LDN: u8 = 0x0B;
const BASE_REG: u8 = 0x60;
const ADDR_OFFSET: u16 = 5;
const DATA_OFFSET: u16 = 6;
const BANK_SELECT: u8 = 0x4E;
const NUVOTON_VENDOR: u16 = 0x5CA3;

fn refused(what: &str) -> SmbusError {
    SmbusError::Driver(format!("refused: {what} is not part of a read-only sequence"))
}

/// Enforces the write allow-list described in the module docs.
pub struct Guarded<B: IsaBus> {
    bus: B,
    sio_port: u16,
    hwm_base: Option<u16>,
    last_index: Option<u8>,
    bank: u8,
    /// A single monitor-register write approved by [`Guarded::hwm_write`]: (bank, index, value).
    approved: Option<(u8, u8, u8)>,
    /// Per fan: the BIOS mode and duty bytes saved before taking control.
    saved: [Option<(u8, u8)>; 7],
}

impl<B: IsaBus> Guarded<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus,
            sio_port: SIO_PORTS[0],
            hwm_base: None,
            last_index: None,
            bank: 0,
            approved: None,
            saved: [None; 7],
        }
    }

    fn select_slot(&mut self, slot: u8) -> Result<(), SmbusError> {
        self.sio_port = *SIO_PORTS.get(slot as usize).ok_or_else(|| refused("slot"))?;
        self.hwm_base = None;
        self.bus.select_slot(slot)
    }

    fn port_out(&mut self, port: u16, value: u8) -> Result<(), SmbusError> {
        let ok = if port == self.sio_port {
            matches!(value, 0x87 | 0xAA)
        } else if Some(port) == self.hwm_base.map(|b| b + ADDR_OFFSET) {
            self.last_index = Some(value);
            true
        } else if Some(port) == self.hwm_base.map(|b| b + DATA_OFFSET) {
            if self.last_index == Some(BANK_SELECT) {
                // Banks 0..=15, or 0x80 (high-byte select for the vendor-ID register 0x4F).
                let ok = value < 0x10 || value == 0x80;
                if ok {
                    self.bank = value;
                }
                ok
            } else {
                // Only the one write that `hwm_write` approved (fan mode / duty, see there).
                let ok = self
                    .last_index
                    .is_some_and(|i| self.approved == Some((self.bank, i, value)));
                self.approved = None;
                ok
            }
        } else {
            false
        };
        if !ok {
            return Err(refused(&format!("writing 0x{value:02X} to port 0x{port:04X}")));
        }
        self.bus.port_out(port, value)
    }

    fn sio_out(&mut self, reg: u8, value: u8) -> Result<(), SmbusError> {
        if reg != LDN_SELECT {
            return Err(refused(&format!("Super I/O register 0x{reg:02X}")));
        }
        self.bus.sio_out(reg, value)
    }

    /// Run `f` with the ISA mutex held, always releasing it.
    fn locked<R>(&mut self, f: impl FnOnce(&mut Self) -> Result<R, SmbusError>) -> Result<R, SmbusError> {
        self.bus.lock()?;
        let r = f(self);
        self.bus.unlock();
        r
    }

    /// Write a fan mode or duty register, only if the fan-control rules allow it:
    /// - only the mode and duty-command registers of the 7 fans;
    /// - only after that fan's BIOS values were saved (so they can always be restored);
    /// - mode: 0 (manual) or the saved value; duty: at least the fan's minimum, or the saved value.
    fn hwm_write(&mut self, addr: u16, value: u8) -> Result<(), SmbusError> {
        let fan_mode = FAN_MODE.iter().position(|&a| a == addr);
        let fan_cmd = FAN_CMD.iter().position(|&a| a == addr);
        let ok = match (fan_mode, fan_cmd) {
            (Some(i), _) => self.saved[i].is_some_and(|(m, _)| value == 0 || value == m),
            (None, Some(i)) => {
                self.saved[i].is_some_and(|(_, c)| value >= duty_raw(min_duty_pct(i)) || value == c)
            }
            _ => false,
        };
        if !ok {
            return Err(refused(&format!(
                "writing 0x{value:02X} to monitor register 0x{addr:03X}"
            )));
        }
        let base = self
            .hwm_base
            .ok_or_else(|| SmbusError::Driver("chip not detected".into()))?;
        self.port_out(base + ADDR_OFFSET, BANK_SELECT)?;
        self.port_out(base + DATA_OFFSET, (addr >> 8) as u8)?;
        self.port_out(base + ADDR_OFFSET, addr as u8)?;
        self.approved = Some(((addr >> 8) as u8, addr as u8, value));
        self.port_out(base + DATA_OFFSET, value)
    }

    /// One hardware-monitor register (`bank << 8 | index`).
    fn hwm_read(&mut self, addr: u16) -> Result<u8, SmbusError> {
        let base = self
            .hwm_base
            .ok_or_else(|| SmbusError::Driver("chip not detected".into()))?;
        self.port_out(base + ADDR_OFFSET, BANK_SELECT)?;
        self.port_out(base + DATA_OFFSET, (addr >> 8) as u8)?;
        self.port_out(base + ADDR_OFFSET, addr as u8)?;
        self.bus.port_in(base + DATA_OFFSET)
    }
}

/// A detected, readable chip.
#[derive(Debug, Clone, PartialEq)]
pub struct Chip {
    pub name: &'static str,
    pub id: u16,
    pub base: u16,
}

fn chip_name(id: u8, rev: u8) -> Option<&'static str> {
    match (id, rev) {
        // Only chips whose register map we use are accepted; others are reported, not read.
        (0xD4, 0x2B) => Some("Nuvoton NCT6798D"),
        _ => None,
    }
}

/// Find a supported chip on either Super I/O slot. Reads only, plus the allowed index writes.
pub fn detect<B: IsaBus>(g: &mut Guarded<B>) -> Result<Chip, SmbusError> {
    let mut seen = Vec::new();
    for slot in 0..2u8 {
        g.select_slot(slot)?;
        let port = g.sio_port;
        let found = g.locked(|g| {
            g.port_out(port, 0x87)?;
            g.port_out(port, 0x87)?;
            let id = g.bus.sio_in(CHIP_ID)?;
            let rev = g.bus.sio_in(CHIP_REV)?;
            let mut out = Err((id, rev));
            if let Some(name) = chip_name(id, rev) {
                g.bus.find_bars()?;
                g.sio_out(LDN_SELECT, HWM_LDN)?;
                let word = |g: &mut Guarded<B>| -> Result<u16, SmbusError> {
                    Ok(((g.bus.sio_in(BASE_REG)? as u16) << 8) | g.bus.sio_in(BASE_REG + 1)? as u16)
                };
                let a = word(g)?;
                std::thread::sleep(std::time::Duration::from_millis(1));
                let b = word(g)?;
                let mut base = a;
                if base & 0x07 == 0x05 {
                    base &= 0xFFF8;
                }
                if a == b && base >= 0x100 && base & 0xF007 == 0 {
                    out = Ok(Chip {
                        name,
                        id: (id as u16) << 8 | rev as u16,
                        base,
                    });
                }
            }
            g.port_out(port, 0xAA)?;
            Ok(out)
        })?;
        match found {
            Ok(chip) => {
                g.hwm_base = Some(chip.base);
                let vendor =
                    g.locked(|g| Ok(((g.hwm_read(0x804F)? as u16) << 8) | g.hwm_read(0x004F)? as u16))?;
                if vendor != NUVOTON_VENDOR {
                    g.hwm_base = None;
                    return Err(SmbusError::Driver(format!(
                        "{} found, but its monitor reads back 0x{vendor:04X}: the BIOS has locked it (left untouched)",
                        chip.name
                    )));
                }
                return Ok(chip);
            }
            Err((id, rev)) if id != 0x00 && id != 0xFF => seen.push(format!("0x{id:02X}{rev:02X}")),
            Err(_) => {}
        }
    }
    Err(SmbusError::Driver(if seen.is_empty() {
        "no Super I/O chip found".into()
    } else {
        format!("Super I/O chip {} is not supported yet", seen.join(", "))
    }))
}

/// Fan tachometer count registers (13-bit count; RPM = 1.35e6 / count) and the chip's pin names.
const FANS: [(u16, &str); 7] = [
    (0x4B0, "SYSFAN"),
    (0x4B2, "CPUFAN"),
    (0x4B4, "AUXFAN0"),
    (0x4B6, "AUXFAN1"),
    (0x4B8, "AUXFAN2"),
    (0x4BA, "AUXFAN3"),
    (0x4CC, "AUXFAN4"),
];

/// Decode a 13-bit fan count. `None` = no sensible reading, `Some(0)` = stopped / not connected.
pub fn fan_rpm(high: u8, low: u8) -> Option<u32> {
    let count = ((high as u32) << 5) | (low as u32 & 0x1F);
    if count >= 0x1FFF {
        Some(0)
    } else if count < 0x15 {
        None
    } else {
        Some((1.35e6 / count as f32).round() as u32)
    }
}

/// Monitored temperature channels: (value reg, half-bit reg, half-bit, source-select reg).
const TEMPS: [(u16, u16, u8, u16); 8] = [
    (0x073, 0x074, 7, 0x100),
    (0x075, 0x076, 7, 0x200),
    (0x077, 0x078, 7, 0x300),
    (0x079, 0x07A, 7, 0x800),
    (0x07B, 0x07C, 7, 0x900),
    (0x07D, 0x07E, 7, 0xA00),
    (0x4A0, 0x49E, 6, 0xB00),
    (0x4A2, 0x4A1, 7, 0xC00),
];

/// Friendly name for a temperature source index (Linux `nct6798_temp_label`).
///
/// Only sources with a fixed meaning are named. The AUXTIN inputs depend on how each board is
/// wired (unconnected ones read nonsense such as 88 °C or −61 °C), so they are not shown.
pub fn temp_label(source: u8) -> Option<&'static str> {
    Some(match source {
        1 => SYSTIN,
        2 => CPUTIN,
        // PECI agent 0 and its calibrated value (what AMD boards route the CPU temperature to).
        16 | 28 => "CPU",
        17 | 29 => "CPU 2",
        _ => return None,
    })
}

const SYSTIN: &str = "Motherboard";
const CPUTIN: &str = "CPU socket";

/// Per-source registers (whole degrees) for SYSTIN and CPUTIN, readable even when no monitoring
/// channel is routed to them (Linux `NCT6798_REG_TEMP_ALTERNATE`).
const ALTERNATES: [(u16, &str); 2] = [(0x490, SYSTIN), (0x491, CPUTIN)];

/// Decode a temperature: signed integer byte plus a half-degree bit; `None` outside −55..=125 °C.
pub fn temp_c(value: u8, half: bool) -> Option<f32> {
    let t = (((value as i8 as i32) << 1) | half as i32) as f32 * 0.5;
    (-55.0..=125.0).contains(&t).then_some(t)
}

/// Read every fan and temperature once (~70 register reads, a few milliseconds).
pub fn read<B: IsaBus>(g: &mut Guarded<B>, chip: &Chip) -> Result<HwSensors, SmbusError> {
    g.locked(|g| {
        let mut fans = Vec::new();
        for (i, (reg, name)) in FANS.into_iter().enumerate() {
            let rpm = fan_rpm(g.hwm_read(reg)?, g.hwm_read(reg + 1)?);
            let duty = Some(duty_pct(g.hwm_read(FAN_OUT[i])?));
            let controlled = g.saved[i].is_some();
            fans.push(FanReading {
                name: name.into(),
                rpm,
                duty,
                controlled,
            });
        }
        let mut temps: Vec<TempReading> = Vec::new();
        for (reg, half_reg, bit, src_reg) in TEMPS {
            let Some(label) = temp_label(g.hwm_read(src_reg)? & 0x1F) else {
                continue;
            };
            if temps.iter().any(|t| t.name == label) {
                continue;
            }
            let half = (g.hwm_read(half_reg)? >> bit) & 1 == 1;
            if let Some(c) = temp_c(g.hwm_read(reg)?, half) {
                temps.push(TempReading {
                    name: label.into(),
                    celsius: c,
                });
            }
        }
        for (reg, label) in ALTERNATES {
            if !temps.iter().any(|t| t.name == label)
                && let Some(c) = temp_c(g.hwm_read(reg)?, false)
            {
                temps.push(TempReading {
                    name: label.into(),
                    celsius: c,
                });
            }
        }
        Ok(HwSensors {
            chip: chip.name.into(),
            fans,
            temps,
        })
    })
}

// ---------------------------------------------------------------- fan control (owner-approved)

/// Per-fan mode register (0 = manual duty) and duty command register (0..=255), and the current
/// duty read-back. Identical in LibreHardwareMonitor (`Nct677X.cs`) and Linux (`nct6775`).
const FAN_MODE: [u16; 7] = [0x102, 0x202, 0x302, 0x802, 0x902, 0xA02, 0xB02];
const FAN_CMD: [u16; 7] = [0x109, 0x209, 0x309, 0x809, 0x909, 0xA09, 0xB09];
const FAN_OUT: [u16; 7] = [0x001, 0x003, 0x011, 0x013, 0x015, 0xA09, 0xB09];

/// Lowest duty EmberSync will ever set: the CPU fan (header 2) never below 40 %, others 30 %.
pub fn min_duty_pct(fan: usize) -> u8 {
    if fan == 1 { 40 } else { 30 }
}

fn duty_raw(pct: u8) -> u8 {
    ((pct.min(100) as u16 * 255 + 50) / 100) as u8
}

fn duty_pct(raw: u8) -> u8 {
    ((raw as u16 * 100 + 127) / 255) as u8
}

/// Index of a fan by its pin name (`CPUFAN` → 1).
pub fn fan_index(name: &str) -> Option<usize> {
    FANS.iter().position(|(_, n)| *n == name)
}

/// Take manual control of one fan at `pct` (clamped to its minimum and 100 %). The BIOS settings
/// are saved first, so [`restore_fan`] can always hand control back. Returns the applied %.
pub fn set_fan_duty<B: IsaBus>(g: &mut Guarded<B>, fan: usize, pct: u8) -> Result<u8, SmbusError> {
    if fan >= FAN_CMD.len() {
        return Err(refused("fan index"));
    }
    let pct = pct.clamp(min_duty_pct(fan), 100);
    g.locked(|g| {
        if g.saved[fan].is_none() {
            let mode = g.hwm_read(FAN_MODE[fan])?;
            let cmd = g.hwm_read(FAN_CMD[fan])?;
            g.saved[fan] = Some((mode, cmd));
            g.hwm_write(FAN_MODE[fan], 0)?;
        }
        g.hwm_write(FAN_CMD[fan], duty_raw(pct))?;
        Ok(pct)
    })
}

/// Give one fan back to the BIOS (writes the exact saved mode and duty bytes).
pub fn restore_fan<B: IsaBus>(g: &mut Guarded<B>, fan: usize) -> Result<(), SmbusError> {
    let Some((mode, cmd)) = g.saved.get(fan).copied().flatten() else {
        return Ok(());
    };
    g.locked(|g| {
        g.hwm_write(FAN_MODE[fan], mode)?;
        g.hwm_write(FAN_CMD[fan], cmd)?;
        g.saved[fan] = None;
        Ok(())
    })
}

/// Give every fan EmberSync controls back to the BIOS. Tries all, reports the first error.
pub fn restore_all<B: IsaBus>(g: &mut Guarded<B>) -> Result<(), SmbusError> {
    let mut first = Ok(());
    for fan in 0..FAN_CMD.len() {
        if let Err(e) = restore_fan(g, fan)
            && first.is_ok()
        {
            first = Err(e);
        }
    }
    first
}

/// Whether EmberSync currently controls each fan.
pub fn controlled<B: IsaBus>(g: &Guarded<B>) -> [bool; 7] {
    g.saved.map(|s| s.is_some())
}

/// Diagnostic for the log: raw temperature-related registers (source selects, monitor values,
/// alternate per-source registers, PECI) as `(register, value)`. Reads only.
pub fn temperature_registers<B: IsaBus>(g: &mut Guarded<B>) -> Result<Vec<(u16, u8)>, SmbusError> {
    let regs = [
        0x100u16, 0x200, 0x300, 0x800, 0x900, 0xA00, 0xB00, 0xC00, 0x621, 0x622, 0x073, 0x074, 0x075, 0x076,
        0x077, 0x078, 0x079, 0x07A, 0x07B, 0x07C, 0x07D, 0x07E, 0x4A0, 0x49E, 0x4A1, 0x4A2, 0x490, 0x491,
        0x492, 0x493, 0x494, 0x495, 0x496, 0x027, 0x150, 0x670, 0x672, 0x674, 0x676, 0x678, 0x67A, 0x4F4,
        0x4F5, 0x400, 0x401, 0x402, 0x404, 0x419, 0x41A,
    ];
    g.locked(|g| regs.iter().map(|&r| Ok((r, g.hwm_read(r)?))).collect())
}

/// Diagnostic for the log: the alternative direct-RPM registers (Linux `NCT6779_REG_FAN`,
/// 0x4C0..), so the two published register maps can be cross-checked on real hardware.
pub fn direct_rpm_registers<B: IsaBus>(g: &mut Guarded<B>) -> Result<Vec<u16>, SmbusError> {
    g.locked(|g| {
        [0x4C0u16, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA, 0x4CE]
            .iter()
            .map(|&r| Ok(((g.hwm_read(r)? as u16) << 8) | g.hwm_read(r + 1)? as u16))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A simulated NCT6798D at 0x2E with its monitor at 0x290.
    #[derive(Default)]
    struct SimChip {
        slot: u8,
        config: bool,
        ldn: u8,
        index: u8,
        bank: u8,
        hwm: HashMap<u16, u8>,
        locked: bool,
        writes: Vec<(u16, u8)>,
    }

    impl SimChip {
        fn nct6798d() -> Self {
            let mut s = Self::default();
            for (a, v) in [(0x804F, 0x5C), (0x004F, 0xA3)] {
                s.hwm.insert(a, v);
            }
            // CPUFAN ≈ 1200 rpm (count 1125 = 0x23 << 5 | 0x05), SYSFAN stopped.
            s.hwm
                .extend([(0x4B2, 0x23), (0x4B3, 0x05), (0x4B0, 0xFF), (0x4B1, 0x1F)]);
            // Source selects: PECI on channel 0, CPUTIN on 1, SYSTIN on 2, rest disabled.
            s.hwm.extend([(0x100, 16), (0x200, 2), (0x300, 1)]);
            // 45.5 °C, 38 °C, 31 °C.
            s.hwm
                .extend([(0x073, 45), (0x074, 0x80), (0x075, 38), (0x077, 31)]);
            s
        }
    }

    impl IsaBus for SimChip {
        fn select_slot(&mut self, slot: u8) -> Result<(), SmbusError> {
            self.slot = slot;
            Ok(())
        }
        fn find_bars(&mut self) -> Result<(), SmbusError> {
            Ok(())
        }
        fn port_in(&mut self, port: u16) -> Result<u8, SmbusError> {
            assert!(self.locked, "port access without the ISA mutex");
            assert_eq!(port, 0x296);
            let addr = if self.index == BANK_SELECT {
                return Ok(self.bank);
            } else {
                (self.bank as u16) << 8 | self.index as u16
            };
            Ok(*self.hwm.get(&addr).unwrap_or(&0))
        }
        fn port_out(&mut self, port: u16, value: u8) -> Result<(), SmbusError> {
            assert!(self.locked, "port access without the ISA mutex");
            self.writes.push((port, value));
            match (port, value) {
                (0x2E, 0x87) => self.config = true,
                (0x2E, 0xAA) => self.config = false,
                (0x295, v) => self.index = v,
                (0x296, v) if self.index == BANK_SELECT => self.bank = v,
                (0x296, v) => {
                    self.hwm.insert((self.bank as u16) << 8 | self.index as u16, v);
                }
                _ => {}
            }
            Ok(())
        }
        fn sio_in(&mut self, reg: u8) -> Result<u8, SmbusError> {
            if self.slot != 0 || !self.config {
                return Ok(0xFF);
            }
            Ok(match (reg, self.ldn) {
                (CHIP_ID, _) => 0xD4,
                (CHIP_REV, _) => 0x2B,
                (0x60, 0x0B) => 0x02,
                (0x61, 0x0B) => 0x90,
                _ => 0,
            })
        }
        fn sio_out(&mut self, reg: u8, value: u8) -> Result<(), SmbusError> {
            assert_eq!(reg, LDN_SELECT);
            self.ldn = value;
            Ok(())
        }
        fn lock(&mut self) -> Result<(), SmbusError> {
            self.locked = true;
            Ok(())
        }
        fn unlock(&mut self) {
            self.locked = false;
        }
    }

    #[test]
    fn detects_and_reads_nct6798d() {
        let mut g = Guarded::new(SimChip::nct6798d());
        let chip = detect(&mut g).unwrap();
        assert_eq!(
            chip,
            Chip {
                name: "Nuvoton NCT6798D",
                id: 0xD42B,
                base: 0x290
            }
        );
        let s = read(&mut g, &chip).unwrap();
        assert_eq!(s.fans[0].rpm, Some(0), "SYSFAN stopped");
        assert_eq!(s.fans[1].rpm, Some(1200));
        let names: Vec<_> = s.temps.iter().map(|t| (t.name.as_str(), t.celsius)).collect();
        assert_eq!(
            names,
            [("CPU", 45.5), ("CPU socket", 38.0), ("Motherboard", 31.0)]
        );
        assert!(!g.bus.locked, "mutex released");
        assert!(!g.bus.config, "config mode exited");
    }

    /// Register values captured on the dev PC (ASUS AM4 board, NCT6798D) on 2026-12-06.
    #[test]
    fn decodes_real_board_dump() {
        let mut sim = SimChip::nct6798d();
        sim.hwm.clear();
        sim.hwm.extend([(0x804F, 0x5C), (0x004F, 0xA3)]);
        let raw = "100=1C 200=1C 300=1C 800=1C 900=03 A00=1C B00=03 C00=FF 621=01 622=02 073=2F 074=80 \
            075=2F 076=80 077=2F 078=80 079=2F 07A=80 07B=58 07C=00 07D=2F 07E=80 4A0=58 49E=00 4A1=21 \
            4A2=FF 490=21 491=26 492=58 493=33 494=C3 495=4F 496=21 027=21 150=26 4F4=2F";
        for kv in raw.split_whitespace() {
            let (k, v) = kv.split_once('=').unwrap();
            sim.hwm.insert(
                u16::from_str_radix(k, 16).unwrap(),
                u8::from_str_radix(v, 16).unwrap(),
            );
        }
        // CPUFAN count 0x51A → 1034 rpm (the direct RPM register read 1034 too).
        sim.hwm.extend([(0x4B2, 0x28), (0x4B3, 0x1A)]);
        let mut g = Guarded::new(sim);
        let chip = detect(&mut g).unwrap();
        let s = read(&mut g, &chip).unwrap();
        assert_eq!(s.fans[1].rpm, Some(1034));
        let names: Vec<_> = s.temps.iter().map(|t| (t.name.as_str(), t.celsius)).collect();
        assert_eq!(
            names,
            [("CPU", 47.5), ("Motherboard", 33.0), ("CPU socket", 38.0)]
        );
    }

    #[test]
    fn only_read_sequence_writes_happen() {
        let mut g = Guarded::new(SimChip::nct6798d());
        let chip = detect(&mut g).unwrap();
        read(&mut g, &chip).unwrap();
        for &(port, v) in &g.bus.writes {
            let ok = matches!(
                (port, v),
                (0x2E, 0x87 | 0xAA) | (0x295, _) | (0x296, 0..=0x0F | 0x80)
            );
            assert!(ok, "unexpected write 0x{v:02X} → 0x{port:04X}");
        }
    }

    #[test]
    fn guard_refuses_other_writes() {
        let mut g = Guarded::new(SimChip::nct6798d());
        let chip = detect(&mut g).unwrap();
        g.bus.locked = true;
        assert!(g.sio_out(0x28, 0x00).is_err(), "never clears the BIOS I/O lock");
        assert!(g.port_out(0x2E, 0x55).is_err());
        assert!(
            g.port_out(chip.base + 6, 0x80).is_err(),
            "data writes only for bank select"
        );
        g.port_out(chip.base + 5, 0x01).unwrap();
        assert!(
            g.port_out(chip.base + 6, 0x01).is_err(),
            "no writes to monitor registers"
        );
        assert!(g.port_out(0x80, 0).is_err());
    }

    #[test]
    fn locked_monitor_is_reported_not_unlocked() {
        let mut sim = SimChip::nct6798d();
        sim.hwm.remove(&0x804F);
        let mut g = Guarded::new(sim);
        let e = detect(&mut g).unwrap_err().to_string();
        assert!(e.contains("locked"), "{e}");
    }

    #[test]
    fn unknown_chip_is_not_read() {
        struct Other;
        impl IsaBus for Other {
            fn select_slot(&mut self, _: u8) -> Result<(), SmbusError> {
                Ok(())
            }
            fn find_bars(&mut self) -> Result<(), SmbusError> {
                panic!("must not probe an unknown chip")
            }
            fn port_in(&mut self, _: u16) -> Result<u8, SmbusError> {
                Ok(0)
            }
            fn port_out(&mut self, _: u16, _: u8) -> Result<(), SmbusError> {
                Ok(())
            }
            fn sio_in(&mut self, reg: u8) -> Result<u8, SmbusError> {
                Ok(if reg == CHIP_ID { 0xC8 } else { 0x03 })
            }
            fn sio_out(&mut self, _: u8, _: u8) -> Result<(), SmbusError> {
                panic!("must not select devices on an unknown chip")
            }
            fn lock(&mut self) -> Result<(), SmbusError> {
                Ok(())
            }
            fn unlock(&mut self) {}
        }
        let e = detect(&mut Guarded::new(Other)).unwrap_err().to_string();
        assert!(e.contains("0xC803 is not supported"), "{e}");
    }

    fn sim_with_bios_fan_settings() -> Guarded<SimChip> {
        let mut sim = SimChip::nct6798d();
        // BIOS: CPU fan in Smart Fan mode (0x40) with duty command 0x60.
        sim.hwm.extend([(0x202, 0x40), (0x209, 0x60)]);
        Guarded::new(sim)
    }

    #[test]
    fn fan_control_saves_then_restores_bios_values() {
        let mut g = sim_with_bios_fan_settings();
        let chip = detect(&mut g).unwrap();
        assert_eq!(set_fan_duty(&mut g, 1, 70).unwrap(), 70);
        assert_eq!(g.bus.hwm[&0x202], 0, "manual mode");
        assert_eq!(g.bus.hwm[&0x209], duty_raw(70));
        assert!(controlled(&g)[1]);
        assert!(read(&mut g, &chip).unwrap().fans[1].controlled);
        restore_fan(&mut g, 1).unwrap();
        assert_eq!(
            (g.bus.hwm[&0x202], g.bus.hwm[&0x209]),
            (0x40, 0x60),
            "exact BIOS bytes back"
        );
        assert!(!controlled(&g)[1]);
    }

    #[test]
    fn fan_duty_never_below_minimum() {
        let mut g = sim_with_bios_fan_settings();
        detect(&mut g).unwrap();
        assert_eq!(set_fan_duty(&mut g, 1, 0).unwrap(), 40, "CPU fan floor");
        assert_eq!(set_fan_duty(&mut g, 6, 5).unwrap(), 30, "other fans floor");
        assert_eq!(g.bus.hwm[&0x209], duty_raw(40));
        // Even a direct write below the floor is refused by the guard.
        g.bus.locked = true;
        assert!(g.hwm_write(0x209, 10).is_err());
        assert!(g.hwm_write(0xB09, duty_raw(29)).is_err());
    }

    #[test]
    fn guard_refuses_writes_to_anything_but_saved_fan_registers() {
        let mut g = sim_with_bios_fan_settings();
        detect(&mut g).unwrap();
        g.bus.locked = true;
        assert!(g.hwm_write(0x209, 200).is_err(), "not saved yet: no write");
        assert!(g.hwm_write(0x075, 1).is_err(), "temperature register");
        assert!(g.hwm_write(0x4B0, 1).is_err(), "tach register");
        assert!(g.hwm_write(0x028, 0).is_err(), "lock-ish register");
        g.bus.locked = false;
        set_fan_duty(&mut g, 1, 50).unwrap();
        g.bus.locked = true;
        assert!(
            g.hwm_write(0x202, 0x10).is_err(),
            "mode: only 0 or the saved value"
        );
        assert!(g.hwm_write(0x102, 0).is_err(), "other fan not saved");
    }

    #[test]
    fn restore_all_returns_every_fan() {
        let mut g = sim_with_bios_fan_settings();
        detect(&mut g).unwrap();
        set_fan_duty(&mut g, 1, 60).unwrap();
        set_fan_duty(&mut g, 6, 60).unwrap();
        restore_all(&mut g).unwrap();
        assert_eq!(controlled(&g), [false; 7]);
    }

    #[test]
    fn decoders() {
        assert_eq!(fan_rpm(0xFF, 0x1F), Some(0));
        assert_eq!(fan_rpm(0, 3), None);
        assert_eq!(temp_c(0xFE, true), Some(-1.5));
        assert_eq!(temp_c(0xFF, true), Some(-0.5));
        assert_eq!(temp_c(127, true), None);
        assert_eq!(temp_label(0), None);
    }
}
