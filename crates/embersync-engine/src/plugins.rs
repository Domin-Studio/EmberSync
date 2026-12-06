//! Interface the engine uses to talk to the (sandboxed) plugin host, implemented in
//! `embersync-plugin`. Keeps the engine independent of the WASM runtime.

use crate::effects::EffectFactory;
use embersync_core::config::PluginSettings;
use embersync_core::ipc::PluginSummary;

pub trait PluginHost: EffectFactory {
    /// (Re)load plugins according to enabled/granted settings. Must never panic.
    fn reload(&mut self, settings: &PluginSettings);
    fn summaries(&self, settings: &PluginSettings) -> Vec<PluginSummary>;
    fn log(&self, id: &str) -> Vec<String>;
}
