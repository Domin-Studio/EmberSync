//! SMBus access through the signed PawnIO driver (https://pawnio.eu), AMD FCH (`SmbusPIIX4`) module.
//!
//! Interface facts (from PawnIOLib and LibreHardwareMonitor; no code copied):
//! - Device `\\?\GLOBALROOT\Device\PawnIO`, opened read/write.
//! - IOCTL_PIO_LOAD_BINARY = (41394 << 16) | (0x821 << 2): input = module bytes.
//! - IOCTL_PIO_EXECUTE_FN  = (41394 << 16) | (0x841 << 2): input = 32-byte ASCII function name followed
//!   by u64 arguments; output = u64 array.
//! - `ioctl_smbus_xfer(addr, read_write(1 = read), command, protocol, data[5])` → out[0..5] data.
//!   Protocols: 1 BYTE, 2 BYTE_DATA, 3 WORD_DATA, 5 BLOCK_DATA (block data = length byte + bytes).
//! - Every transfer holds the system-wide mutex `Global\Access_SMBUS.HTP.Method`, which other
//!   hardware tools also use, so EmberSync never collides with them mid-transfer.
//!
//! The module binary is not bundled: the UI downloads the official signed module release from
//! GitHub and verifies its SHA-256 ([`MODULES_ZIP_SHA256`]) before it is ever loaded.

#![cfg(windows)]

use crate::smbus::{Smbus, SmbusError};
use std::ffi::c_void;

pub const MODULES_RELEASE: &str =
    "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip";
pub const MODULES_ZIP_SHA256: &str = "09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d";
pub const SMBUS_MODULE: &str = "SmbusPIIX4.bin";

const IOCTL_LOAD: u32 = (41394 << 16) | (0x821 << 2);
const IOCTL_EXECUTE: u32 = (41394 << 16) | (0x841 << 2);
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_ABANDONED: u32 = 0x80;
const INVALID: isize = -1;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sa: *const c_void,
        disp: u32,
        flags: u32,
        tmpl: isize,
    ) -> isize;
    fn DeviceIoControl(
        h: isize,
        code: u32,
        inb: *const c_void,
        inl: u32,
        outb: *mut c_void,
        outl: u32,
        ret: *mut u32,
        ov: *mut c_void,
    ) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn CreateMutexW(sa: *const c_void, initial: i32, name: *const u16) -> isize;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn ReleaseMutex(h: isize) -> i32;
    fn GetLastError() -> u32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Is the PawnIO driver installed (device present)?
#[allow(dead_code)]
pub fn installed() -> bool {
    PawnIo::open().is_ok()
}

pub struct PawnIo {
    h: isize,
}

impl PawnIo {
    pub fn open() -> Result<Self, SmbusError> {
        let name = wide(r"\\?\GLOBALROOT\Device\PawnIO");
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                3,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                0,
            )
        };
        if h == INVALID || h == 0 {
            let e = unsafe { GetLastError() };
            return Err(SmbusError::Driver(match e {
                2 | 3 => "PawnIO is not installed".into(),
                5 => "PawnIO needs administrator rights".into(),
                other => format!("cannot open PawnIO (error {other})"),
            }));
        }
        Ok(Self { h })
    }

    pub fn load(&mut self, module: &[u8]) -> Result<(), SmbusError> {
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.h,
                IOCTL_LOAD,
                module.as_ptr() as _,
                module.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut ret,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(SmbusError::Driver(format!(
                "PawnIO refused the module (error {})",
                unsafe { GetLastError() }
            )));
        }
        Ok(())
    }

    pub fn execute(&mut self, func: &str, input: &[u64], out_len: usize) -> Result<Vec<u64>, SmbusError> {
        if func.len() >= 32 {
            return Err(SmbusError::Driver("function name too long".into()));
        }
        let mut buf = vec![0u8; 32 + input.len() * 8];
        buf[..func.len()].copy_from_slice(func.as_bytes());
        for (i, v) in input.iter().enumerate() {
            buf[32 + i * 8..40 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        let mut out = vec![0u64; out_len];
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.h,
                IOCTL_EXECUTE,
                buf.as_ptr() as _,
                buf.len() as u32,
                out.as_mut_ptr() as _,
                (out_len * 8) as u32,
                &mut ret,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(SmbusError::Driver(format!("{func} failed (error {})", unsafe {
                GetLastError()
            })));
        }
        Ok(out)
    }
}

impl Drop for PawnIo {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.h);
        }
    }
}

const P_BYTE: u64 = 1;
const P_BYTE_DATA: u64 = 2;
const P_WORD_DATA: u64 = 3;
const P_BLOCK_DATA: u64 = 5;

/// SMBus over PawnIO + SmbusPIIX4 (AMD FCH, e.g. B550/X570/B650).
pub struct PawnIoSmbus {
    io: PawnIo,
    mutex: isize,
}

impl PawnIoSmbus {
    /// Open PawnIO and load the verified module bytes.
    pub fn new(module: &[u8]) -> Result<Self, SmbusError> {
        let mut io = PawnIo::open()?;
        io.load(module)?;
        let id = io.execute("ioctl_identity", &[], 3)?;
        let tag = id[0].to_le_bytes();
        if !tag.starts_with(b"PIIX4") {
            return Err(SmbusError::Driver(
                "SMBus module did not identify as PIIX4".into(),
            ));
        }
        let name = wide(r"Global\Access_SMBUS.HTP.Method");
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        Ok(Self { io, mutex })
    }

    fn xfer(
        &mut self,
        addr: u8,
        read: bool,
        cmd: u8,
        proto: u64,
        data: [u64; 5],
    ) -> Result<[u64; 5], SmbusError> {
        if self.mutex != 0 {
            let w = unsafe { WaitForSingleObject(self.mutex, 250) };
            if w != WAIT_OBJECT_0 && w != WAIT_ABANDONED {
                return Err(SmbusError::Driver(
                    "SMBus is busy (another program holds it)".into(),
                ));
            }
        }
        let mut input = vec![addr as u64, read as u64, cmd as u64, proto];
        input.extend_from_slice(&data);
        let r = self.io.execute("ioctl_smbus_xfer", &input, 5);
        if self.mutex != 0 {
            unsafe {
                ReleaseMutex(self.mutex);
            }
        }
        let out = r.map_err(|_| SmbusError::NoDevice(addr))?;
        let mut a = [0u64; 5];
        a.copy_from_slice(&out[..5]);
        Ok(a)
    }
}

impl Drop for PawnIoSmbus {
    fn drop(&mut self) {
        if self.mutex != 0 {
            unsafe {
                CloseHandle(self.mutex);
            }
        }
    }
}

impl Smbus for PawnIoSmbus {
    fn read_byte(&mut self, addr: u8) -> Result<u8, SmbusError> {
        Ok(self.xfer(addr, true, 0, P_BYTE, [0; 5])?[0] as u8)
    }
    fn read_byte_data(&mut self, addr: u8, cmd: u8) -> Result<u8, SmbusError> {
        Ok(self.xfer(addr, true, cmd, P_BYTE_DATA, [0; 5])?[0] as u8)
    }
    fn write_byte_data(&mut self, addr: u8, cmd: u8, value: u8) -> Result<(), SmbusError> {
        self.xfer(addr, false, cmd, P_BYTE_DATA, [value as u64, 0, 0, 0, 0])
            .map(|_| ())
    }
    fn write_word_data(&mut self, addr: u8, cmd: u8, value: u16) -> Result<(), SmbusError> {
        self.xfer(addr, false, cmd, P_WORD_DATA, [value as u64, 0, 0, 0, 0])
            .map(|_| ())
    }
    fn write_block_data(&mut self, addr: u8, cmd: u8, data: &[u8]) -> Result<(), SmbusError> {
        if data.len() > 32 {
            return Err(SmbusError::Driver("block too long".into()));
        }
        // i2c_smbus_data union: block[0] = length, block[1..] = bytes, packed into u64s.
        let mut bytes = [0u8; 40];
        bytes[0] = data.len() as u8;
        bytes[1..1 + data.len()].copy_from_slice(data);
        let mut words = [0u64; 5];
        for (i, w) in words.iter_mut().enumerate() {
            *w = u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
        }
        self.xfer(addr, false, cmd, P_BLOCK_DATA, words).map(|_| ())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PawnIoStatus {
    NotInstalled,
    /// Installed; opening it needs administrator rights (the elevated helper does this).
    NeedsAdmin,
    Available,
}

/// Driver status as seen from the current (possibly unelevated) process.
pub fn status() -> PawnIoStatus {
    match PawnIo::open() {
        Ok(_) => PawnIoStatus::Available,
        Err(SmbusError::Driver(m)) if m.contains("administrator") => PawnIoStatus::NeedsAdmin,
        Err(_) => PawnIoStatus::NotInstalled,
    }
}

/// Official PawnIO installer (signed edition) and its SHA-256 as published by GitHub.
pub const INSTALLER_URL: &str =
    "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
pub const INSTALLER_SHA256: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
/// Scheduled task that starts the RAM helper with highest privileges at logon (and on demand).
pub const HELPER_TASK: &str = r"EmberSync\RAM helper";

/// PawnIO's signed `LpcIO` module, from the same pinned modules release.
pub const LPC_MODULE: &str = "LpcIO.bin";

/// Super I/O access over PawnIO + `LpcIO` (used read-only, see [`crate::superio`]).
pub struct PawnIoLpc {
    io: PawnIo,
    mutex: isize,
}

impl PawnIoLpc {
    pub fn new(module: &[u8]) -> Result<Self, SmbusError> {
        let mut io = PawnIo::open()?;
        io.load(module)?;
        // Shared with LibreHardwareMonitor, FanControl, HWiNFO etc. so we never interleave.
        let name = wide(r"Global\Access_ISABUS.HTP.Method");
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        Ok(Self { io, mutex })
    }
}

impl Drop for PawnIoLpc {
    fn drop(&mut self) {
        if self.mutex != 0 {
            unsafe {
                CloseHandle(self.mutex);
            }
        }
    }
}

impl crate::superio::IsaBus for PawnIoLpc {
    fn select_slot(&mut self, slot: u8) -> Result<(), SmbusError> {
        self.io
            .execute("ioctl_select_slot", &[slot as u64], 0)
            .map(|_| ())
    }
    fn find_bars(&mut self) -> Result<(), SmbusError> {
        self.io.execute("ioctl_find_bars", &[], 0).map(|_| ())
    }
    fn port_in(&mut self, port: u16) -> Result<u8, SmbusError> {
        Ok(self.io.execute("ioctl_pio_inb", &[port as u64], 1)?[0] as u8)
    }
    fn port_out(&mut self, port: u16, value: u8) -> Result<(), SmbusError> {
        self.io
            .execute("ioctl_pio_outb", &[port as u64, value as u64], 0)
            .map(|_| ())
    }
    fn sio_in(&mut self, reg: u8) -> Result<u8, SmbusError> {
        Ok(self.io.execute("ioctl_superio_inb", &[reg as u64], 1)?[0] as u8)
    }
    fn sio_out(&mut self, reg: u8, value: u8) -> Result<(), SmbusError> {
        self.io
            .execute("ioctl_superio_outb", &[reg as u64, value as u64], 0)
            .map(|_| ())
    }
    fn lock(&mut self) -> Result<(), SmbusError> {
        if self.mutex != 0 {
            let w = unsafe { WaitForSingleObject(self.mutex, 250) };
            if w != WAIT_OBJECT_0 && w != WAIT_ABANDONED {
                return Err(SmbusError::Driver(
                    "ISA bus is busy (another monitoring tool holds it)".into(),
                ));
            }
        }
        Ok(())
    }
    fn unlock(&mut self) {
        if self.mutex != 0 {
            unsafe {
                ReleaseMutex(self.mutex);
            }
        }
    }
}
