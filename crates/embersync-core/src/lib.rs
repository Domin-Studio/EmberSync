//! EmberSync core: hardware-independent data model shared by the service, the UI and drivers.
//!
//! Nothing in this crate talks to hardware, the network or the GUI. It defines:
//! - [`color`]: RGB/HSV maths used by effects and drivers.
//! - [`device`]: device identity, zones/LED geometry and support status.
//! - [`settings`]: the universal *typed* peripheral settings model (DPI, polling rate, sidetone…).
//! - [`effect`]: effect specifications, parameters and targets.
//! - [`layout`]: placement of devices on the shared canvas used for synchronised effects.
//! - [`profile`]: named bundles of lighting + device settings.
//! - [`config`]: crash-safe persistence (atomic writes + backups + validation).
//! - [`ipc`]: the service <-> UI protocol.

pub mod brand;
pub mod color;
pub mod config;
pub mod device;
pub mod effect;
pub mod fans;
pub mod ipc;
pub mod layout;
pub mod paths;
pub mod profile;
pub mod settings;

pub use color::Rgb;

/// The application version, used for plugin/theme compatibility checks.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
