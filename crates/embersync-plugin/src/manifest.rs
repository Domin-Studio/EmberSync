//! `ember-plugin.json` — the plugin manifest. Everything in it is untrusted until [`validate`] passes.

use crate::permissions::Permission;
use embersync_core::effect::{ParamDescriptor, ParamKind, ParamValue};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MANIFEST_FILE: &str = "ember-plugin.json";
pub const MANIFEST_SCHEMA: u32 = 1;
/// Guest ABI version implemented by this host (see `docs/plugins/sdk.md`).
pub const ABI_VERSION: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    /// Adds lighting effects (implemented).
    Effect,
    /// Adds a device integration through host-mediated HID (ABI reserved, not yet enabled).
    Device,
    /// Provides monitoring values (ABI reserved, not yet enabled).
    Monitor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dependency {
    pub id: String,
    /// Semver requirement, e.g. `^1.2`.
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectDecl {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub params: Vec<ParamDescriptor>,
}

fn default_category() -> String {
    "Community".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub version: String,
    pub min_embersync: String,
    #[serde(default = "default_platforms")]
    pub platforms: Vec<String>,
    #[serde(rename = "type")]
    pub kind: PluginKind,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    pub entry: String,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub documentation: String,
    /// Path of a changelog file inside the package (e.g. `CHANGELOG.md`).
    #[serde(default)]
    pub changelog: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub effects: Vec<EffectDecl>,
    /// SHA-256 (hex) of every other file in the package. Unlisted files are rejected.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

fn default_platforms() -> Vec<String> {
    vec!["any".into()]
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("manifest is not valid JSON: {0}")]
    Json(String),
    #[error("unsupported manifest schema {0} (this EmberSync understands {MANIFEST_SCHEMA})")]
    Schema(u32),
    #[error("invalid field '{field}': {reason}")]
    Field { field: &'static str, reason: String },
    #[error("plugin requires EmberSync {required} or newer (this is {current})")]
    TooNew { required: String, current: String },
    #[error("plugin does not support this platform ({0})")]
    Platform(String),
    #[error("plugin type '{0:?}' is not supported by this version of EmberSync yet")]
    KindUnsupported(PluginKind),
}

fn field(field: &'static str, reason: impl Into<String>) -> ManifestError {
    ManifestError::Field {
        field,
        reason: reason.into(),
    }
}

/// Plugin IDs: lowercase reverse-DNS style, `[a-z0-9-]` segments separated by dots, 3..=64 chars.
pub fn valid_id(id: &str) -> bool {
    (3..=64).contains(&id.len())
        && id.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && !id.starts_with('-')
}

fn valid_https(url: &str) -> bool {
    url.is_empty() || (url.starts_with("https://") && url.len() < 300 && !url.contains(char::is_whitespace))
}

pub fn current_platform() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x64"
    } else {
        "other"
    }
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        if bytes.len() > 256 * 1024 {
            return Err(field("manifest", "larger than 256 KiB"));
        }
        serde_json::from_slice(bytes).map_err(|e| ManifestError::Json(e.to_string()))
    }

    pub fn version(&self) -> Version {
        Version::parse(&self.version).unwrap_or(Version::new(0, 0, 0))
    }

    /// Full validation against the running EmberSync version. Pure (no I/O).
    pub fn validate(&self, app_version: &str) -> Result<(), ManifestError> {
        if self.schema != MANIFEST_SCHEMA {
            return Err(ManifestError::Schema(self.schema));
        }
        if !valid_id(&self.id) {
            return Err(field(
                "id",
                "use lowercase reverse-DNS, e.g. 'io.github.alice.aurora'",
            ));
        }
        let text = |f: &'static str, v: &str, max: usize| {
            if v.trim().is_empty()
                || v.chars().count() > max
                || v.chars().any(|c| c.is_control() && c != '\n')
            {
                Err(field(f, format!("must be 1..={max} printable characters")))
            } else {
                Ok(())
            }
        };
        text("name", &self.name, 48)?;
        text("author", &self.author, 64)?;
        text("description", &self.description, 600)?;
        Version::parse(&self.version).map_err(|e| field("version", e.to_string()))?;
        let min = Version::parse(&self.min_embersync).map_err(|e| field("min_embersync", e.to_string()))?;
        let app = Version::parse(app_version).unwrap_or(Version::new(0, 0, 0));
        if min > app {
            return Err(ManifestError::TooNew {
                required: min.to_string(),
                current: app.to_string(),
            });
        }
        if !self
            .platforms
            .iter()
            .any(|p| p == "any" || p == current_platform())
        {
            return Err(ManifestError::Platform(self.platforms.join(", ")));
        }
        if self.kind != PluginKind::Effect {
            return Err(ManifestError::KindUnsupported(self.kind));
        }
        for p in &self.permissions {
            if Permission::parse(p).is_none() {
                return Err(field("permissions", format!("unknown permission '{p}'")));
            }
        }
        if !self
            .permissions
            .iter()
            .any(|p| p == Permission::RegisterEffects.key())
        {
            return Err(field(
                "permissions",
                "effect plugins must request 'effects.register'",
            ));
        }
        for d in &self.dependencies {
            if !valid_id(&d.id) || d.id == self.id {
                return Err(field("dependencies", format!("invalid dependency id '{}'", d.id)));
            }
            VersionReq::parse(&d.version).map_err(|e| field("dependencies", format!("{}: {e}", d.id)))?;
        }
        if !crate::package::safe_relative_path(&self.entry) || !self.entry.ends_with(".wasm") {
            return Err(field(
                "entry",
                "must be a relative path to a .wasm file inside the package",
            ));
        }
        if !self.files.contains_key(&self.entry) {
            return Err(field("entry", "entry file is not listed in 'files'"));
        }
        if !self.changelog.is_empty() && !self.files.contains_key(&self.changelog) {
            return Err(field("changelog", "changelog file is not listed in 'files'"));
        }
        for (path, hash) in &self.files {
            if !crate::package::safe_relative_path(path) || path == MANIFEST_FILE {
                return Err(field("files", format!("bad path '{path}'")));
            }
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(field("files", format!("bad sha256 for '{path}'")));
            }
        }
        if !valid_https(&self.repository) || !valid_https(&self.documentation) {
            return Err(field("repository", "URLs must be https://"));
        }
        if self.effects.is_empty() || self.effects.len() > 32 {
            return Err(field("effects", "an effect plugin must declare 1..=32 effects"));
        }
        let mut ids = HashSet::new();
        for e in &self.effects {
            if !valid_id(&e.id) || e.id.contains('.') || !ids.insert(&e.id) {
                return Err(field(
                    "effects",
                    format!("effect id '{}' invalid or duplicated", e.id),
                ));
            }
            text("effects.name", &e.name, 48)?;
            if e.params.len() > 24 {
                return Err(field("effects.params", "at most 24 parameters"));
            }
            let mut keys = HashSet::new();
            for p in &e.params {
                if p.key.is_empty() || p.key.len() > 32 || !keys.insert(&p.key) {
                    return Err(field(
                        "effects.params",
                        format!("bad or duplicate key '{}'", p.key),
                    ));
                }
                if p.sanitize(&p.default).is_none() {
                    return Err(field(
                        "effects.params",
                        format!("default for '{}' does not match its kind", p.key),
                    ));
                }
                if let ParamKind::Float { min, max, .. } = p.kind
                    && !(min.is_finite() && max.is_finite() && min < max)
                {
                    return Err(field("effects.params", format!("bad range for '{}'", p.key)));
                }
                if let (ParamKind::Choice { options }, ParamValue::Choice(_)) = (&p.kind, &p.default)
                    && (options.is_empty() || options.len() > 32)
                {
                    return Err(field(
                        "effects.params",
                        format!("'{}' needs 1..=32 options", p.key),
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn requested_permissions(&self) -> Vec<Permission> {
        self.permissions
            .iter()
            .filter_map(|p| Permission::parse(p))
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample() -> Manifest {
        Manifest {
            schema: 1,
            id: "io.github.alice.aurora".into(),
            name: "Aurora".into(),
            description: "Northern lights".into(),
            author: "Alice".into(),
            version: "1.2.0".into(),
            min_embersync: "0.1.0".into(),
            platforms: vec!["any".into()],
            kind: PluginKind::Effect,
            permissions: vec!["effects.register".into()],
            dependencies: vec![],
            entry: "plugin.wasm".into(),
            repository: "https://github.com/alice/aurora".into(),
            documentation: String::new(),
            changelog: String::new(),
            license: "MIT".into(),
            effects: vec![EffectDecl {
                id: "aurora".into(),
                name: "Aurora".into(),
                description: String::new(),
                category: "Ambient".into(),
                params: vec![ParamDescriptor {
                    key: "speed".into(),
                    label: "Speed".into(),
                    kind: ParamKind::Float {
                        min: 0.0,
                        max: 5.0,
                        step: 0.05,
                    },
                    default: ParamValue::Float(1.0),
                }],
            }],
            files: [("plugin.wasm".to_string(), "a".repeat(64))].into(),
        }
    }

    #[test]
    fn sample_is_valid() {
        sample().validate("0.1.0").unwrap();
    }

    #[test]
    fn rejects_bad_fields() {
        let cases: Vec<(&str, Box<dyn Fn(&mut Manifest)>)> = vec![
            ("id upper", Box::new(|m| m.id = "Bad.ID".into())),
            ("id traversal", Box::new(|m| m.id = "../x".into())),
            ("version", Box::new(|m| m.version = "one".into())),
            ("entry outside", Box::new(|m| m.entry = "../evil.wasm".into())),
            ("entry exe", Box::new(|m| m.entry = "plugin.exe".into())),
            ("entry unlisted", Box::new(|m| m.files.clear())),
            (
                "unknown perm",
                Box::new(|m| m.permissions.push("filesystem.all".into())),
            ),
            ("no effects perm", Box::new(|m| m.permissions.clear())),
            ("http url", Box::new(|m| m.repository = "http://evil".into())),
            ("schema", Box::new(|m| m.schema = 9)),
            (
                "dup effect",
                Box::new(|m| {
                    let e = m.effects[0].clone();
                    m.effects.push(e)
                }),
            ),
            (
                "bad default",
                Box::new(|m| m.effects[0].params[0].default = ParamValue::Bool(true)),
            ),
            (
                "bad hash",
                Box::new(|m| {
                    m.files.insert("x.md".into(), "zz".into());
                }),
            ),
            (
                "self dep",
                Box::new(|m| {
                    m.dependencies.push(Dependency {
                        id: m.id.clone(),
                        version: "1".into(),
                    })
                }),
            ),
            ("device kind", Box::new(|m| m.kind = PluginKind::Device)),
        ];
        for (name, mutate) in cases {
            let mut m = sample();
            mutate(&mut m);
            assert!(m.validate("0.1.0").is_err(), "{name} should be rejected");
        }
    }

    #[test]
    fn rejects_newer_min_version() {
        let mut m = sample();
        m.min_embersync = "9.0.0".into();
        assert!(matches!(m.validate("0.1.0"), Err(ManifestError::TooNew { .. })));
    }

    #[test]
    fn ids() {
        assert!(valid_id("com.example.fx"));
        assert!(valid_id("fx-pack"));
        assert!(!valid_id("a"));
        assert!(!valid_id("com..x"));
        assert!(!valid_id("com/x"));
        assert!(!valid_id("COM.x"));
    }
}
