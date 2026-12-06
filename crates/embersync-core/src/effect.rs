//! Effect specifications: *what* should be rendered, independent of how.

use crate::Rgb;
use crate::device::DeviceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A parameter value. Effects read these through typed helpers with defaults, so a preset
/// missing a key (older version) or containing a wrong type still renders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ParamValue {
    Float(f32),
    Bool(bool),
    Color(Rgb),
    Palette(Vec<Rgb>),
    Choice(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamKind {
    Float { min: f32, max: f32, step: f32 },
    Bool,
    Color,
    Palette { max_colors: u8 },
    Choice { options: Vec<(String, String)> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamDescriptor {
    pub key: String,
    pub label: String,
    pub kind: ParamKind,
    pub default: ParamValue,
}

impl ParamDescriptor {
    /// Clamp/validate an incoming value. Returns `None` if it cannot be used (wrong type).
    pub fn sanitize(&self, v: &ParamValue) -> Option<ParamValue> {
        match (&self.kind, v) {
            (ParamKind::Float { min, max, .. }, ParamValue::Float(x)) if x.is_finite() => {
                Some(ParamValue::Float(x.clamp(*min, *max)))
            }
            (ParamKind::Bool, ParamValue::Bool(_)) | (ParamKind::Color, ParamValue::Color(_)) => {
                Some(v.clone())
            }
            (ParamKind::Palette { max_colors }, ParamValue::Palette(p)) if !p.is_empty() => Some(
                ParamValue::Palette(p.iter().copied().take(*max_colors as usize).collect()),
            ),
            (ParamKind::Choice { options }, ParamValue::Choice(c)) if options.iter().any(|(k, _)| k == c) => {
                Some(v.clone())
            }
            _ => None,
        }
    }
}

/// External inputs an effect needs. The engine only starts capturing audio/screen/sensors while an
/// active effect requires them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputSource {
    Audio,
    Screen,
    Sensors,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectDescriptor {
    /// `builtin:<name>` or `plugin:<plugin-id>/<effect>`.
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub params: Vec<ParamDescriptor>,
    pub inputs: Vec<InputSource>,
}

/// A concrete effect choice with parameters, as stored in profiles and presets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectSpec {
    pub effect: String,
    #[serde(default)]
    pub params: BTreeMap<String, ParamValue>,
}

impl EffectSpec {
    pub fn new(effect: &str) -> Self {
        Self {
            effect: effect.into(),
            params: BTreeMap::new(),
        }
    }
    pub fn with(mut self, key: &str, v: ParamValue) -> Self {
        self.params.insert(key.into(), v);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    Device { device: DeviceId },
    Zone { device: DeviceId, zone: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    pub target: Target,
    pub spec: EffectSpec,
}

/// Lighting for the whole system: one synchronised base effect across the canvas plus optional
/// per-device / per-zone overrides (later overrides win).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightingState {
    pub base: EffectSpec,
    #[serde(default)]
    pub overrides: Vec<Assignment>,
    /// Global brightness 0..=100.
    #[serde(default = "default_brightness")]
    pub brightness: u8,
}

fn default_brightness() -> u8 {
    100
}

impl Default for LightingState {
    fn default() -> Self {
        Self {
            base: EffectSpec::new("builtin:rainbow_wave"),
            overrides: Vec::new(),
            brightness: 100,
        }
    }
}

/// A saved, shareable effect preset (`*.ember-preset.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectPreset {
    pub name: String,
    pub spec: EffectSpec,
}
