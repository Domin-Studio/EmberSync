//! Crash-safe JSON persistence and the service configuration schema.
//!
//! Writes go to `<file>.tmp`, are flushed to disk, the previous file is kept as `<file>.bak`, and the
//! temp file is atomically renamed over the original. Loading falls back to the backup if the main
//! file is missing or corrupt, and to defaults if both are — corrupt files are preserved as
//! `<file>.corrupt-<n>` for diagnostics instead of being overwritten.

use crate::device::DeviceId;
use crate::layout::Layout;
use crate::profile::Profile;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    RestoredFromBackup,
    Defaulted,
    /// Both main and backup were unreadable; defaults used, corrupt files preserved.
    RecoveredFromCorruption,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Atomically write `value` as pretty JSON to `path`, keeping the previous version as `.bak`.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = sibling(path, ".tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut f, value).map_err(std::io::Error::other)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
    }
    if path.exists() {
        let _ = std::fs::copy(path, sibling(path, ".bak"));
    }
    std::fs::rename(&tmp, path)
}

fn try_load<T: DeserializeOwned>(path: &Path) -> Option<Result<T, ()>> {
    let bytes = std::fs::read(path).ok()?;
    // Hand-edited files often gain a UTF-8 BOM (Notepad, PowerShell 5); that isn't corruption.
    let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    Some(serde_json::from_slice(json).map_err(|e| {
        tracing::warn!(path = %path.display(), error = %e, "config file is corrupt");
    }))
}

fn quarantine(path: &Path) {
    for n in 0..100 {
        let q = sibling(path, &format!(".corrupt-{n}"));
        if !q.exists() {
            let _ = std::fs::rename(path, q);
            return;
        }
    }
}

/// Load JSON with backup fallback. Never fails: returns defaults in the worst case.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> (T, LoadOutcome) {
    let bak = sibling(path, ".bak");
    match try_load::<T>(path) {
        Some(Ok(v)) => return (v, LoadOutcome::Loaded),
        Some(Err(())) => {
            quarantine(path);
            if let Some(Ok(v)) = try_load::<T>(&bak) {
                return (v, LoadOutcome::RestoredFromBackup);
            }
            return (T::default(), LoadOutcome::RecoveredFromCorruption);
        }
        None => {}
    }
    match try_load::<T>(&bak) {
        Some(Ok(v)) => (v, LoadOutcome::RestoredFromBackup),
        _ => (T::default(), LoadOutcome::Defaulted),
    }
}

/// A user-configured network lighting device (WLED etc. over DDP).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkDevice {
    pub name: String,
    /// `host` or `host:port`; port defaults to 4048 (DDP).
    pub address: String,
    pub led_count: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenRgbBridge {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
}

impl Default for OpenRgbBridge {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".into(),
            port: 6742,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSettings {
    /// Upper bound for animated effects. Static effects render once.
    pub max_fps: u8,
    /// Dim lighting to off while the workstation is locked.
    pub off_when_locked: bool,
    /// Refresh rate for RAM lighting (each frame costs SMBus time the driver busy-waits on).
    pub ram_fps: u8,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            max_fps: 30,
            off_when_locked: false,
            ram_fps: 10,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    /// plugin id -> enabled
    pub enabled: BTreeMap<String, bool>,
    /// plugin id -> permissions the user granted (subset of what the manifest requests).
    pub granted: BTreeMap<String, Vec<String>>,
    /// Allows loading unpacked plugins from a local folder (`plugins/dev/<id>`).
    pub developer_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServiceConfig {
    pub schema: u32,
    pub active_profile: String,
    pub profiles: Vec<Profile>,
    pub layout: Layout,
    /// User-set LED counts for resizable zones (ARGB headers).
    pub zone_sizes: BTreeMap<DeviceId, BTreeMap<String, u16>>,
    pub disabled_devices: BTreeSet<DeviceId>,
    /// Friendly names chosen by the user.
    pub device_names: BTreeMap<DeviceId, String>,
    pub network_devices: Vec<NetworkDevice>,
    pub openrgb: OpenRgbBridge,
    pub render: RenderSettings,
    pub plugins: PluginSettings,
    /// Show three simulated devices (keyboard, mousepad, strip) for trying EmberSync without hardware.
    pub demo_devices: bool,
    /// Drive RAM lighting through the elevated SMBus helper (PawnIO).
    pub ram_lighting: bool,
    /// Fan control per fan pin name (e.g. `CPUFAN`). Missing = BIOS control.
    #[serde(default)]
    pub fans: std::collections::BTreeMap<String, crate::fans::FanMode>,
    /// Pause, effect rotation and favourites.
    #[serde(default)]
    pub playback: Playback,
}

/// "Now playing" controls.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    /// Animation frozen: the current effect keeps showing its current frame (and uses no CPU).
    pub paused: bool,
    /// Switch to the next effect every N minutes (0 = off). Runs in the service, UI closed or not.
    pub rotate_minutes: u16,
    /// Next / rotation picks a random effect instead of the next one.
    pub shuffle: bool,
    /// Favourite effect ids. Next, previous and rotation cycle through these when there are any.
    pub favorites: Vec<String>,
}

pub const SCHEMA_VERSION: u32 = 1;

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            schema: SCHEMA_VERSION,
            active_profile: "gaming".into(),
            profiles: Profile::defaults(),
            layout: Layout::default(),
            zone_sizes: BTreeMap::new(),
            disabled_devices: BTreeSet::new(),
            device_names: BTreeMap::new(),
            network_devices: Vec::new(),
            openrgb: OpenRgbBridge::default(),
            render: RenderSettings::default(),
            plugins: PluginSettings::default(),
            demo_devices: false,
            ram_lighting: false,
            fans: Default::default(),
            playback: Default::default(),
        }
    }
}

impl ServiceConfig {
    /// Repair anything a hand-edited or old config could get wrong. Returns a list of fixes made.
    pub fn validate(&mut self) -> Vec<String> {
        let mut fixes = Vec::new();
        if self.profiles.is_empty() {
            self.profiles = Profile::defaults();
            fixes.push("no profiles: restored defaults".to_string());
        }
        let mut seen = BTreeSet::new();
        for p in &mut self.profiles {
            let clean = Profile::sanitize_id(&p.id);
            let mut id = clean.clone();
            let mut n = 2;
            while !seen.insert(id.clone()) {
                id = format!("{clean}-{n}");
                n += 1;
            }
            if id != p.id {
                fixes.push(format!("profile id '{}' renamed to '{id}'", p.id));
                p.id = id;
            }
            if p.lighting.brightness > 100 {
                p.lighting.brightness = 100;
                fixes.push(format!("profile '{}' brightness clamped", p.id));
            }
        }
        if !self.profiles.iter().any(|p| p.id == self.active_profile) {
            self.active_profile = self.profiles[0].id.clone();
            fixes.push("active profile missing: switched to first profile".into());
        }
        self.playback.rotate_minutes = self.playback.rotate_minutes.min(24 * 60);
        self.playback
            .favorites
            .retain(|f| !f.is_empty() && f.len() <= 160);
        self.playback.favorites.dedup();
        self.playback.favorites.truncate(200);
        let fans = std::mem::take(&mut self.fans);
        self.fans = fans
            .into_iter()
            .filter(|(k, m)| !k.is_empty() && k.len() <= 16 && *m != crate::fans::FanMode::Bios)
            .map(|(k, m)| (k, m.sanitized()))
            .collect();
        if !(1..=15).contains(&self.render.ram_fps) {
            self.render.ram_fps = self.render.ram_fps.clamp(1, 15);
            fixes.push("ram_fps clamped to 1..=15".into());
        }
        if !(1..=60).contains(&self.render.max_fps) {
            self.render.max_fps = self.render.max_fps.clamp(1, 60);
            fixes.push("max_fps clamped to 1..=60".into());
        }
        for p in self.layout.placements.values_mut() {
            *p = p.sanitized();
        }
        self.network_devices
            .retain(|d| d.led_count > 0 && d.led_count <= 4096 && !d.address.trim().is_empty());
        fixes
    }

    pub fn active_profile(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_profile)
            .unwrap_or(&self.profiles[0])
    }

    pub fn active_profile_mut(&mut self) -> &mut Profile {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == self.active_profile)
            .unwrap_or(0);
        &mut self.profiles[idx]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_roundtrip_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let mut cfg = ServiceConfig::default();
        save_json(&path, &cfg).unwrap();
        cfg.active_profile = "work".into();
        save_json(&path, &cfg).unwrap();
        let (loaded, outcome): (ServiceConfig, _) = load_json(&path);
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(loaded.active_profile, "work");
        // Backup holds the previous version.
        let (bak, _): (ServiceConfig, _) = load_json(&sibling(&path, ".bak"));
        assert_eq!(bak.active_profile, "gaming");
    }

    #[test]
    fn corrupt_file_falls_back_to_backup_and_is_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let mut cfg = ServiceConfig::default();
        cfg.active_profile = "music".into();
        save_json(&path, &cfg).unwrap();
        save_json(&path, &cfg).unwrap(); // creates .bak
        std::fs::write(&path, b"{ this is not json").unwrap();
        let (loaded, outcome): (ServiceConfig, _) = load_json(&path);
        assert_eq!(outcome, LoadOutcome::RestoredFromBackup);
        assert_eq!(loaded.active_profile, "music");
        assert!(sibling(&path, ".corrupt-0").exists());
    }

    #[test]
    fn utf8_bom_is_not_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        std::fs::write(&path, b"\xEF\xBB\xBF{\"active_profile\":\"music\"}").unwrap();
        let (loaded, _): (ServiceConfig, _) = load_json(&path);
        assert_eq!(loaded.active_profile, "music");
        assert!(!sibling(&path, ".corrupt-0").exists());
    }

    #[test]
    fn missing_everything_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (cfg, outcome): (ServiceConfig, _) = load_json(&dir.path().join("none.json"));
        assert_eq!(outcome, LoadOutcome::Defaulted);
        assert!(!cfg.profiles.is_empty());
    }

    #[test]
    fn both_corrupt_recovers_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        std::fs::write(&path, b"garbage").unwrap();
        std::fs::write(sibling(&path, ".bak"), b"garbage").unwrap();
        let (_cfg, outcome): (ServiceConfig, _) = load_json(&path);
        assert_eq!(outcome, LoadOutcome::RecoveredFromCorruption);
    }

    #[test]
    fn validate_repairs() {
        let mut cfg = ServiceConfig {
            profiles: vec![],
            active_profile: "nope".into(),
            ..Default::default()
        };
        cfg.render.max_fps = 0;
        let fixes = cfg.validate();
        assert!(!fixes.is_empty());
        assert!(!cfg.profiles.is_empty());
        assert_eq!(cfg.active_profile, cfg.profiles[0].id);
        assert_eq!(cfg.render.max_fps, 1);

        let mut cfg = ServiceConfig::default();
        cfg.profiles[1].id = cfg.profiles[0].id.clone();
        cfg.validate();
        assert_ne!(cfg.profiles[0].id, cfg.profiles[1].id);
    }

    #[test]
    fn unknown_fields_and_missing_fields_tolerated() {
        let cfg: ServiceConfig =
            serde_json::from_str(r#"{"active_profile":"work","future_field":1}"#).unwrap();
        assert_eq!(cfg.active_profile, "work");
        assert_eq!(cfg.render.max_fps, 30);
    }
}
