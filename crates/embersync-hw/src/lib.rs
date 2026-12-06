//! EmberSync hardware layer.
//!
//! Safety rules enforced here:
//! - Only devices in the [`registry`] allow-list (exact VID/PID + interface/usage page) are ever
//!   opened. Unknown devices are never sent anything.
//! - No kernel drivers, no SMBus/PCI register access. USB HID and network protocols only.
//! - Every setting value is validated against the driver's own descriptor before any bytes are built.
//! - Drivers that need a request/response handshake verify response headers before trusting data.

pub mod discovery;
pub mod driver;
pub mod drivers;
pub mod pawnio;
pub mod registry;
pub mod smbios;
pub mod smbus;
pub mod transport;

pub use driver::{Driver, HwError};
