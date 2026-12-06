//! Effect trait and the built-in effect library.
//!
//! Effects are *spatial*: they receive every LED's position on the shared canvas, so one effect
//! instance flows seamlessly across devices regardless of their LED counts. Rendering writes into a
//! caller-owned buffer — effects never allocate per frame.

mod builtin;

pub use builtin::{BuiltinFactory, builtin_descriptors};

use crate::inputs::InputFrame;
use embersync_core::Rgb;
use embersync_core::effect::{EffectDescriptor, EffectSpec, ParamDescriptor, ParamValue};

pub struct RenderCtx<'a> {
    /// Seconds since the effect started.
    pub t: f32,
    /// Seconds since the previous frame.
    pub dt: f32,
    /// Canvas positions (`0..=1`) of the LEDs being rendered, same length as the output slice.
    pub positions: &'a [[f32; 2]],
    pub inputs: &'a InputFrame,
}

pub trait Effect: Send {
    fn render(&mut self, ctx: &RenderCtx<'_>, out: &mut [Rgb]);
    /// `false` if the output only changes when parameters change (static colour, gradient).
    fn animated(&self) -> bool {
        true
    }
}

/// Creates effect instances from specs. Built-ins and the plugin host both implement this.
pub trait EffectFactory: Send {
    fn descriptors(&self) -> Vec<EffectDescriptor>;
    fn create(&self, spec: &EffectSpec) -> Option<Box<dyn Effect>>;
}

/// Typed, validated access to effect parameters with defaults from the descriptor.
pub struct Params<'a> {
    pub desc: &'a [ParamDescriptor],
    pub spec: &'a EffectSpec,
}

impl Params<'_> {
    fn get(&self, key: &str) -> Option<ParamValue> {
        let d = self.desc.iter().find(|d| d.key == key)?;
        self.spec
            .params
            .get(key)
            .and_then(|v| d.sanitize(v))
            .or_else(|| Some(d.default.clone()))
    }
    pub fn f(&self, key: &str) -> f32 {
        match self.get(key) {
            Some(ParamValue::Float(f)) => f,
            _ => 0.0,
        }
    }
    pub fn color(&self, key: &str) -> Rgb {
        match self.get(key) {
            Some(ParamValue::Color(c)) => c,
            _ => Rgb::WHITE,
        }
    }
    pub fn palette(&self, key: &str) -> Vec<Rgb> {
        match self.get(key) {
            Some(ParamValue::Palette(p)) => p,
            _ => vec![Rgb::EMBER_CYAN, Rgb::EMBER_PURPLE, Rgb::EMBER_MAGENTA],
        }
    }
    pub fn choice(&self, key: &str) -> String {
        match self.get(key) {
            Some(ParamValue::Choice(c)) => c,
            _ => String::new(),
        }
    }
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(ParamValue::Bool(true)))
    }
}

/// Project a canvas position onto a direction, giving a scalar in roughly `0..=1`.
#[inline]
pub fn project(dir: &str, p: [f32; 2]) -> f32 {
    match dir {
        "left" => 1.0 - p[0],
        "down" => p[1],
        "up" => 1.0 - p[1],
        "out" => ((p[0] - 0.5).powi(2) + (p[1] - 0.5).powi(2)).sqrt() * std::f32::consts::SQRT_2,
        "in" => 1.0 - ((p[0] - 0.5).powi(2) + (p[1] - 0.5).powi(2)).sqrt() * std::f32::consts::SQRT_2,
        _ => p[0],
    }
}
