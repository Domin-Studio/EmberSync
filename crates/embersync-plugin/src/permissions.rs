//! Plugin permissions. A plugin gets *only* the host functions backing the permissions that are both
//! requested in its manifest **and** granted by the user. Everything else is not linked at all —
//! calls to it fail with "unknown import" at load time or return a "denied" value.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    RegisterEffects,
    ReadDevices,
    ReadSensors,
    ReadAudio,
    ReadScreen,
    Storage,
}

impl Permission {
    pub const ALL: [Permission; 6] = [
        Permission::RegisterEffects,
        Permission::ReadDevices,
        Permission::ReadSensors,
        Permission::ReadAudio,
        Permission::ReadScreen,
        Permission::Storage,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::RegisterEffects => "effects.register",
            Self::ReadDevices => "devices.read",
            Self::ReadSensors => "sensors.read",
            Self::ReadAudio => "audio.read",
            Self::ReadScreen => "screen.read",
            Self::Storage => "storage",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == s)
    }

    /// Plain-language description shown in the permission review dialog.
    pub fn describe(self) -> &'static str {
        match self {
            Self::RegisterEffects => "Add lighting effects to EmberSync",
            Self::ReadDevices => "See the names and LED layout of your lighting devices",
            Self::ReadSensors => "Read CPU load, memory use and system temperature",
            Self::ReadAudio => "React to the loudness and frequency bands of system audio (no recording)",
            Self::ReadScreen => "Read a low-resolution (≈64 px) colour summary of your screen",
            Self::Storage => "Store up to 64 KiB of its own settings",
        }
    }

    /// Whether granting this could expose something sensitive. Shown with a warning colour.
    pub fn sensitive(self) -> bool {
        matches!(self, Self::ReadScreen | Self::ReadAudio)
    }
}

/// Permissions a plugin may actually use: requested ∩ granted.
pub fn effective(requested: &[String], granted: &[String]) -> Vec<Permission> {
    requested
        .iter()
        .filter(|r| granted.contains(r))
        .filter_map(|r| Permission::parse(r))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_is_intersection() {
        let req = vec![
            "effects.register".into(),
            "audio.read".into(),
            "screen.read".into(),
        ];
        let granted = vec!["effects.register".into(), "screen.read".into(), "storage".into()];
        assert_eq!(
            effective(&req, &granted),
            vec![Permission::RegisterEffects, Permission::ReadScreen]
        );
    }

    #[test]
    fn roundtrip_keys() {
        for p in Permission::ALL {
            assert_eq!(Permission::parse(p.key()), Some(p));
        }
        assert_eq!(Permission::parse("network.any"), None);
    }
}
