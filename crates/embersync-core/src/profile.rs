//! Profiles: named bundles of lighting and per-device settings (DPI, polling rate, sidetone…).

use crate::Rgb;
use crate::device::DeviceId;
use crate::effect::{EffectSpec, LightingState, ParamValue};
use crate::settings::SettingValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub lighting: LightingState,
    /// Only settings the user explicitly chose are stored and applied. EmberSync never
    /// "resets" a device setting the user has not touched.
    #[serde(default)]
    pub device_settings: BTreeMap<DeviceId, BTreeMap<String, SettingValue>>,
    /// Executable names (e.g. `cs2.exe`) that activate this profile automatically.
    #[serde(default)]
    pub auto_activate_for: Vec<String>,
}

impl Profile {
    pub fn new(id: &str, name: &str, lighting: LightingState) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            lighting,
            device_settings: BTreeMap::new(),
            auto_activate_for: Vec::new(),
        }
    }

    /// Sanitise ids so they can be used as file names and in IPC.
    pub fn sanitize_id(raw: &str) -> String {
        let s: String = raw
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .take(40)
            .collect();
        let s = s.trim_matches('-').to_string();
        if s.is_empty() { "profile".into() } else { s }
    }

    /// Starter profiles created on first run.
    pub fn defaults() -> Vec<Profile> {
        let solid = |c: Rgb| EffectSpec::new("builtin:static").with("color", ParamValue::Color(c));
        vec![
            Profile::new("gaming", "Gaming", LightingState::default()),
            Profile::new(
                "work",
                "Work",
                LightingState {
                    base: solid(Rgb::new(255, 244, 229)),
                    overrides: vec![],
                    brightness: 40,
                },
            ),
            Profile::new(
                "movies",
                "Movies",
                LightingState {
                    base: EffectSpec::new("builtin:breathing")
                        .with("color", ParamValue::Color(Rgb::EMBER_PURPLE))
                        .with("speed", ParamValue::Float(0.3)),
                    overrides: vec![],
                    brightness: 25,
                },
            ),
            Profile::new(
                "music",
                "Music",
                LightingState {
                    base: EffectSpec::new("builtin:audio_spectrum"),
                    overrides: vec![],
                    brightness: 100,
                },
            ),
            Profile::new(
                "minimal",
                "Minimal",
                LightingState {
                    base: solid(Rgb::EMBER_CYAN),
                    overrides: vec![],
                    brightness: 15,
                },
            ),
            Profile::new(
                "off",
                "Lights off",
                LightingState {
                    base: solid(Rgb::BLACK),
                    overrides: vec![],
                    brightness: 0,
                },
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_sanitised() {
        assert_eq!(Profile::sanitize_id("My FPS Profile!"), "my-fps-profile");
        assert_eq!(Profile::sanitize_id("../../etc"), "etc");
        assert_eq!(Profile::sanitize_id("!!!"), "profile");
    }

    #[test]
    fn defaults_unique_ids() {
        let d = Profile::defaults();
        let mut ids: Vec<_> = d.iter().map(|p| &p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), d.len());
    }
}
