//! EmberSync hardware layer.
//!
//! Safety rules enforced here:
//! - Only devices in the [`registry`] allow-list (exact VID/PID + interface/usage page) are ever
//!   opened. Unknown devices are never sent anything.
//! - USB HID and network protocols in the unprivileged service. SMBus (RAM) and Super I/O (sensors,
//!   owner-approved fan control) only in the separate elevated helper, through the signed PawnIO driver,
//!   behind write allow-lists ([`smbus::GuardedSmbus`], [`superio::Guarded`]). No PCI config access.
//! - Every setting value is validated against the driver's own descriptor before any bytes are built.
//! - Drivers that need a request/response handshake verify response headers before trusting data.

pub mod discovery;
pub mod driver;
pub mod drivers;
pub mod pawnio;
pub mod registry;
pub mod smbios;
pub mod smbus;
pub mod superio;
pub mod transport;

pub use driver::{Driver, HwError};
