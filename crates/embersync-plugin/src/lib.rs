//! EmberSync plugin system.
//!
//! - [`manifest`]: the `ember-plugin.json` schema and validation.
//! - [`permissions`]: the capability model.
//! - [`package`]: `.emberplugin` archive validation (zip-bomb, traversal and integrity checks).
//! - [`install`]: atomic install/update/rollback, dependencies, per-plugin data.
//! - [`host`] (feature `runtime`): the sandboxed WebAssembly host used by the service.

pub mod install;
pub mod manifest;
pub mod package;
pub mod permissions;

#[cfg(feature = "runtime")]
pub mod host;
