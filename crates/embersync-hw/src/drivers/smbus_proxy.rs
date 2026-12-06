//! RAM sticks driven through the elevated `embersync-smbus` helper. The service itself never touches
//! the SMBus; it only sends colour frames for sticks the helper has identified.

use crate::driver::{Driver, HwError};
use crate::transport::TransportError;
use embersync_core::Rgb;
use embersync_core::device::*;
use embersync_core::ipc::smbus::{Request, Response, Stick, pipe_name};
use embersync_core::ipc::{read_frame, write_frame};
use std::sync::{Arc, Mutex};

pub type HelperConn = Arc<Mutex<std::fs::File>>;

/// Connect to the helper and list its sticks. `None` if the helper isn't running.
pub fn connect() -> Option<(HelperConn, Vec<Stick>)> {
    let mut pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_name())
        .ok()?;
    write_frame(&mut pipe, &Request::List).ok()?;
    match read_frame(&mut pipe).ok()? {
        Response::Sticks { sticks } => Some((Arc::new(Mutex::new(pipe)), sticks)),
        _ => None,
    }
}

pub struct RamStick {
    conn: HelperConn,
    addr: u8,
    key: String,
    info: DeviceInfo,
}

impl RamStick {
    pub fn new(conn: HelperConn, stick: &Stick, slot: usize) -> Self {
        let info = DeviceInfo {
            id: DeviceId(format!("crucial-ballistix:smbus:{:02x}", stick.addr)),
            name: format!("Crucial Ballistix RGB (stick {})", slot + 1),
            vendor: "Crucial".into(),
            kind: DeviceKind::Memory,
            driver: "crucial-ballistix".into(),
            connection: Connection::Usb { vid: 0, pid: stick.addr as u16, interface: -1 },
            support: SupportLevel::Experimental,
            firmware: (!stick.version.is_empty()).then(|| stick.version.clone()),
            zones: vec![Zone::linear("leds", "LEDs", crate::drivers::crucial::LEDS as u16)],
            capabilities: Capabilities { direct_lighting: true, firmware_info: true, ..Default::default() },
            settings: vec![],
            notes: vec![
                "Controlled through the PawnIO driver by EmberSync's RAM helper. EmberSync never writes to the memory's SPD chip.".into(),
            ],
        };
        Self {
            conn,
            addr: stick.addr,
            key: format!("smbus:{:02x}", stick.addr),
            info,
        }
    }
}

impl Driver for RamStick {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        let mut pipe = self
            .conn
            .lock()
            .map_err(|_| HwError::Protocol("helper connection poisoned".into()))?;
        let gone = |_| HwError::Transport(TransportError::Disconnected);
        write_frame(
            &mut *pipe,
            &Request::SetColors {
                addr: self.addr,
                colors: colors.to_vec(),
            },
        )
        .map_err(gone)?;
        match read_frame(&mut *pipe).map_err(gone)? {
            Response::Ok => Ok(()),
            Response::Error { message } => Err(HwError::Protocol(message)),
            Response::Sticks { .. } => Err(HwError::Protocol("unexpected helper response".into())),
        }
    }
}
