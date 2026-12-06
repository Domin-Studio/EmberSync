//! EmberSync engine: effects, synchronised rendering, adaptive scheduling and device management.

pub mod devices;
pub mod effects;
pub mod engine;
pub mod hwmon;
pub mod inputs;
pub mod plugins;

pub use engine::Engine;
