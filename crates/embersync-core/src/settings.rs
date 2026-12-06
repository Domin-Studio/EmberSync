//! Universal typed peripheral-settings model.
//!
//! Drivers *describe* the settings their hardware really supports with [`SettingDescriptor`]s;
//! the UI renders them generically. Common concepts (DPI, polling rate) use well-known keys so
//! profiles can apply them across brands, while vendor-specific settings simply use their own keys.

use crate::Rgb;
use serde::{Deserialize, Serialize};

/// Well-known setting keys shared across manufacturers.
pub mod keys {
    pub const DPI_STAGES: &str = "dpi_stages";
    pub const POLLING_RATE: &str = "polling_rate";
    pub const BRIGHTNESS: &str = "hw_brightness";
    pub const BATTERY: &str = "battery";
    pub const CHARGING: &str = "charging";
    pub const SIDETONE: &str = "sidetone";
    pub const SLEEP_TIMER: &str = "sleep_timer";
    pub const DIM_TIMER: &str = "dim_timer";
    pub const INACTIVE_TIME: &str = "inactive_time";
    pub const CONNECTION_STATUS: &str = "connection_status";
}

/// Which device-page tab a setting belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingGroup {
    Performance,
    Lighting,
    Buttons,
    Audio,
    Power,
    Info,
}

impl SettingGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Lighting => "Lighting",
            Self::Buttons => "Buttons / Keys",
            Self::Audio => "Audio",
            Self::Power => "Power",
            Self::Info => "Device information",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingKind {
    Toggle,
    Range {
        min: i64,
        max: i64,
        step: i64,
        unit: String,
    },
    Choice {
        options: Vec<ChoiceOption>,
    },
    DpiStages {
        min: u32,
        max: u32,
        step: u32,
        max_stages: u8,
    },
    Color,
    /// Read-only status value reported by the device (battery, firmware…).
    Status,
    /// A one-shot operation (e.g. "Save to onboard memory"). Triggered with `SettingValue::Bool(true)`.
    Action {
        button: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub value: i64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingDescriptor {
    pub key: String,
    pub label: String,
    pub group: SettingGroup,
    pub kind: SettingKind,
    pub help: String,
    /// Whether the device remembers the value itself (onboard memory) after it is saved.
    pub stored_on_device: bool,
    /// Whether the current value can be read back from hardware. If false, EmberSync can only
    /// show the value it last applied, and shows "unknown" until the user sets one.
    pub readable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum SettingValue {
    Bool(bool),
    Int(i64),
    Text(String),
    Color(Rgb),
    DpiStages(DpiStages),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStages {
    pub stages: Vec<u32>,
    pub active: u8,
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum SettingError {
    #[error("unknown setting '{0}'")]
    Unknown(String),
    #[error("setting '{0}' is read-only")]
    ReadOnly(String),
    #[error("value has the wrong type for '{0}'")]
    WrongType(String),
    #[error("value out of range for '{key}': {detail}")]
    OutOfRange { key: String, detail: String },
}

impl SettingDescriptor {
    /// Validate a value against this descriptor. Drivers call this before touching hardware, so a
    /// buggy UI, profile or plugin can never send an out-of-spec value to a device.
    pub fn validate(&self, v: &SettingValue) -> Result<(), SettingError> {
        let oor = |detail: String| SettingError::OutOfRange {
            key: self.key.clone(),
            detail,
        };
        match (&self.kind, v) {
            (SettingKind::Status, _) => Err(SettingError::ReadOnly(self.key.clone())),
            (SettingKind::Toggle, SettingValue::Bool(_)) => Ok(()),
            (SettingKind::Action { .. }, SettingValue::Bool(true)) => Ok(()),
            (SettingKind::Color, SettingValue::Color(_)) => Ok(()),
            (SettingKind::Range { min, max, step, .. }, SettingValue::Int(x)) => {
                if x < min || x > max {
                    return Err(oor(format!("{x} not in {min}..={max}")));
                }
                if *step > 1 && (x - min) % step != 0 {
                    return Err(oor(format!("{x} is not a multiple of {step}")));
                }
                Ok(())
            }
            (SettingKind::Choice { options }, SettingValue::Int(x)) => {
                if options.iter().any(|o| o.value == *x) {
                    Ok(())
                } else {
                    Err(oor(format!("{x} is not an allowed option")))
                }
            }
            (
                SettingKind::DpiStages {
                    min,
                    max,
                    step,
                    max_stages,
                },
                SettingValue::DpiStages(d),
            ) => {
                if d.stages.is_empty() || d.stages.len() > *max_stages as usize {
                    return Err(oor(format!("1..={max_stages} stages required")));
                }
                if d.active as usize >= d.stages.len() {
                    return Err(oor("active stage out of range".into()));
                }
                for s in &d.stages {
                    if s < min || s > max || (s - min) % step.max(&1) != 0 {
                        return Err(oor(format!("{s} DPI not in {min}..={max} step {step}")));
                    }
                }
                Ok(())
            }
            _ => Err(SettingError::WrongType(self.key.clone())),
        }
    }
}

/// Convenience constructors for drivers.
impl SettingDescriptor {
    pub fn status(key: &str, label: &str, group: SettingGroup) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind: SettingKind::Status,
            help: String::new(),
            stored_on_device: false,
            readable: true,
        }
    }
    pub fn choice(key: &str, label: &str, group: SettingGroup, options: &[(i64, &str)]) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind: SettingKind::Choice {
                options: options
                    .iter()
                    .map(|(v, l)| ChoiceOption {
                        value: *v,
                        label: (*l).into(),
                    })
                    .collect(),
            },
            help: String::new(),
            stored_on_device: false,
            readable: false,
        }
    }
    pub fn range(
        key: &str,
        label: &str,
        group: SettingGroup,
        min: i64,
        max: i64,
        step: i64,
        unit: &str,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind: SettingKind::Range {
                min,
                max,
                step,
                unit: unit.into(),
            },
            help: String::new(),
            stored_on_device: false,
            readable: false,
        }
    }
    pub fn action(key: &str, label: &str, group: SettingGroup, button: &str) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind: SettingKind::Action {
                button: button.into(),
            },
            help: String::new(),
            stored_on_device: false,
            readable: false,
        }
    }
    pub fn readable(mut self) -> Self {
        self.readable = true;
        self
    }
    pub fn toggle(key: &str, label: &str, group: SettingGroup) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind: SettingKind::Toggle,
            help: String::new(),
            stored_on_device: false,
            readable: false,
        }
    }
    pub fn with_help(mut self, h: &str) -> Self {
        self.help = h.into();
        self
    }
    pub fn on_device(mut self) -> Self {
        self.stored_on_device = true;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_validation() {
        let d = SettingDescriptor::range("x", "X", SettingGroup::Power, 0, 20, 5, "min");
        assert!(d.validate(&SettingValue::Int(10)).is_ok());
        assert!(d.validate(&SettingValue::Int(21)).is_err());
        assert!(d.validate(&SettingValue::Int(7)).is_err());
        assert!(matches!(
            d.validate(&SettingValue::Bool(true)),
            Err(SettingError::WrongType(_))
        ));
    }

    #[test]
    fn dpi_validation() {
        let d = SettingDescriptor {
            key: keys::DPI_STAGES.into(),
            label: "DPI".into(),
            group: SettingGroup::Performance,
            kind: SettingKind::DpiStages {
                min: 100,
                max: 18000,
                step: 100,
                max_stages: 5,
            },
            help: String::new(),
            stored_on_device: true,
            readable: false,
        };
        let ok = SettingValue::DpiStages(DpiStages {
            stages: vec![400, 800, 1600],
            active: 1,
        });
        assert!(d.validate(&ok).is_ok());
        for bad in [
            DpiStages {
                stages: vec![],
                active: 0,
            },
            DpiStages {
                stages: vec![400; 6],
                active: 0,
            },
            DpiStages {
                stages: vec![450],
                active: 0,
            },
            DpiStages {
                stages: vec![400],
                active: 1,
            },
            DpiStages {
                stages: vec![20000],
                active: 0,
            },
        ] {
            assert!(
                d.validate(&SettingValue::DpiStages(bad.clone())).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn status_is_read_only() {
        let d = SettingDescriptor::status(keys::BATTERY, "Battery", SettingGroup::Power);
        assert_eq!(
            d.validate(&SettingValue::Int(1)),
            Err(SettingError::ReadOnly("battery".into()))
        );
    }

    #[test]
    fn choice_validation() {
        let d = SettingDescriptor::choice(
            "p",
            "P",
            SettingGroup::Performance,
            &[(1000, "1000 Hz"), (500, "500 Hz")],
        );
        assert!(d.validate(&SettingValue::Int(500)).is_ok());
        assert!(d.validate(&SettingValue::Int(250)).is_err());
    }
}
