use crate::transport::TransportError;
use embersync_core::Rgb;
use embersync_core::device::DeviceInfo;
use embersync_core::settings::{SettingDescriptor, SettingError, SettingValue};
use std::time::Duration;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum HwError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("unexpected response from device: {0}")]
    Protocol(String),
    #[error("not supported by this device")]
    Unsupported,
    #[error(transparent)]
    Setting(#[from] SettingError),
}

impl HwError {
    pub fn is_disconnect(&self) -> bool {
        matches!(self, HwError::Transport(TransportError::Disconnected))
    }
}

/// One physical (or virtual) lighting/peripheral device.
///
/// Drivers are owned by a single engine thread; methods may block briefly on I/O.
pub trait Driver: Send {
    fn info(&self) -> &DeviceInfo;

    /// A key unique to the physical connection (HID path, IP address) used for hot-plug tracking.
    fn hw_key(&self) -> &str;

    /// Push LED colours. `colors.len() == info().led_count()`, zones in declaration order.
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError>;

    /// Minimum time between colour frames for devices on slow buses. `None` = as fast as frames come.
    fn min_frame_interval(&self) -> Option<Duration> {
        None
    }

    /// Some devices revert to their own effect if not refreshed. `None` = state persists.
    fn keepalive(&self) -> Option<Duration> {
        None
    }

    /// Apply a validated setting. Default: unsupported.
    fn apply_setting(&mut self, _key: &str, _value: &SettingValue) -> Result<(), HwError> {
        Err(HwError::Unsupported)
    }

    /// Read status/readable settings (battery, firmware, current DPI where readable).
    fn read_status(&mut self) -> Result<Vec<(String, SettingValue)>, HwError> {
        Ok(Vec::new())
    }

    /// Change the LED count of a resizable zone (e.g. ARGB header).
    fn resize_zone(&mut self, _zone: &str, _leds: u16) -> Result<(), HwError> {
        Err(HwError::Unsupported)
    }

    /// Called before the driver is dropped on clean shutdown.
    fn shutdown(&mut self) {}
}

/// Look up and validate a setting against the driver's own descriptors.
pub fn validate_setting<'a>(
    info: &'a DeviceInfo,
    key: &str,
    value: &SettingValue,
) -> Result<&'a SettingDescriptor, HwError> {
    let d = info
        .settings
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| HwError::Setting(SettingError::Unknown(key.into())))?;
    d.validate(value)?;
    Ok(d)
}

/// Resize a zone in a `DeviceInfo`, enforcing its declared bounds.
pub fn resize_zone_info(info: &mut DeviceInfo, zone: &str, leds: u16) -> Result<(), HwError> {
    let z = info
        .zones
        .iter_mut()
        .find(|z| z.id == zone)
        .ok_or(HwError::Unsupported)?;
    let (min, max) = z.resizable.ok_or(HwError::Unsupported)?;
    if leds < min || leds > max {
        return Err(HwError::Setting(SettingError::OutOfRange {
            key: zone.into(),
            detail: format!("{leds} LEDs not in {min}..={max}"),
        }));
    }
    z.led_count = leds;
    Ok(())
}
