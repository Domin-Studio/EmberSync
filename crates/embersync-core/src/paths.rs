//! Well-known locations. Everything lives under `%APPDATA%\EmberSync` (roaming config) and
//! `%LOCALAPPDATA%\EmberSync` (logs, caches). `EMBERSYNC_HOME` overrides both (tests, portable).

use std::path::PathBuf;

fn base(var: &str) -> PathBuf {
    if let Some(h) = std::env::var_os("EMBERSYNC_HOME") {
        return PathBuf::from(h);
    }
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir())
        .join("EmberSync")
}

pub fn config_dir() -> PathBuf {
    base("APPDATA")
}
pub fn data_dir() -> PathBuf {
    base("LOCALAPPDATA")
}
pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}
pub fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}
pub fn plugins_dir() -> PathBuf {
    config_dir().join("plugins")
}
pub fn themes_dir() -> PathBuf {
    config_dir().join("themes")
}
pub fn presets_dir() -> PathBuf {
    config_dir().join("presets")
}
pub fn service_config() -> PathBuf {
    config_dir().join("service.json")
}
pub fn ui_config() -> PathBuf {
    config_dir().join("ui.json")
}
