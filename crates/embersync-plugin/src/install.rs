//! Installed-plugin registry on disk.
//!
//! ```text
//! plugins/
//!   <id>/                 installed package contents + .install.json
//!   dev/<id>/             unpacked developer folders (loaded only in developer mode)
//!   data/<id>/            plugin private storage — survives updates and reinstalls
//!   .staging/ .backup/    used during atomic install/update
//! ```

use crate::manifest::{MANIFEST_FILE, Manifest};
use crate::package::{PackageError, ValidatedPlugin, sha256_hex, validate_plugin_dir};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const RECORD_FILE: &str = ".install.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InstallSource {
    /// Installed from a GitHub catalogue listing.
    Marketplace {
        catalogue: String,
        listing_status: String,
    },
    /// Imported from a local `.emberplugin` file.
    Sideload { file_name: String },
    /// Unpacked folder in `plugins/dev` (developer mode).
    Developer,
}

impl InstallSource {
    pub fn label(&self) -> String {
        match self {
            Self::Marketplace { listing_status, .. } => format!("Marketplace ({listing_status})"),
            Self::Sideload { file_name } => format!("Manual import ({file_name})"),
            Self::Developer => "Developer folder".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallRecord {
    pub source: InstallSource,
    pub installed_at: u64,
    pub package_sha256: String,
}

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub record: InstallRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPlan {
    Fresh,
    Update { from: String },
    Reinstall,
    Downgrade { from: String },
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("missing dependencies: {0}")]
    Dependencies(String),
    #[error("i/o error: {0}")]
    Io(String),
}

fn io(e: impl std::fmt::Display) -> InstallError {
    InstallError::Io(e.to_string())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn nonce() -> String {
    format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

pub fn data_dir(root: &Path, id: &str) -> PathBuf {
    root.join("data").join(id)
}

/// Read one installed plugin folder (re-validating its manifest and file hashes).
fn read_installed(dir: &Path, app_version: &str) -> Result<InstalledPlugin, String> {
    let manifest = Manifest::parse(&std::fs::read(dir.join(MANIFEST_FILE)).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    manifest.validate(app_version).map_err(|e| e.to_string())?;
    for (path, hash) in &manifest.files {
        let bytes = std::fs::read(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
        if !sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
            return Err(format!("{path} was modified after installation"));
        }
    }
    let record = std::fs::read(dir.join(RECORD_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(InstallRecord {
            source: InstallSource::Developer,
            installed_at: 0,
            package_sha256: String::new(),
        });
    Ok(InstalledPlugin {
        manifest,
        dir: dir.to_path_buf(),
        record,
    })
}

/// All installed plugins. Broken ones are returned as errors (shown in the UI, never loaded).
pub fn list_installed(
    root: &Path,
    app_version: &str,
    include_dev: bool,
) -> Vec<Result<InstalledPlugin, (PathBuf, String)>> {
    let mut out = Vec::new();
    let mut scan = |dir: &Path, dev: bool| {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || (!dev && (name == "dev" || name == "data")) {
                continue;
            }
            let res = if dev {
                validate_plugin_dir(&e.path(), app_version)
                    .map(|v| InstalledPlugin {
                        manifest: v.manifest,
                        dir: e.path(),
                        record: InstallRecord {
                            source: InstallSource::Developer,
                            installed_at: 0,
                            package_sha256: String::new(),
                        },
                    })
                    .map_err(|err| err.to_string())
            } else {
                read_installed(&e.path(), app_version)
            };
            out.push(res.map_err(|err| (e.path(), err)));
        }
    };
    scan(root, false);
    if include_dev {
        scan(&root.join("dev"), true);
    }
    out
}

pub fn find_installed(root: &Path, id: &str, app_version: &str) -> Option<InstalledPlugin> {
    read_installed(&root.join(id), app_version).ok()
}

pub fn plan(root: &Path, v: &ValidatedPlugin, app_version: &str) -> InstallPlan {
    match find_installed(root, &v.manifest.id, app_version) {
        None => InstallPlan::Fresh,
        Some(cur) => {
            let (a, b) = (cur.manifest.version(), v.manifest.version());
            if b > a {
                InstallPlan::Update { from: a.to_string() }
            } else if b == a {
                InstallPlan::Reinstall
            } else {
                InstallPlan::Downgrade { from: a.to_string() }
            }
        }
    }
}

/// Unmet dependencies of `m` given what is installed.
pub fn missing_dependencies(root: &Path, m: &Manifest, app_version: &str) -> Vec<String> {
    m.dependencies
        .iter()
        .filter(|d| {
            let req = VersionReq::parse(&d.version).unwrap_or(VersionReq::STAR);
            !find_installed(root, &d.id, app_version).is_some_and(|p| req.matches(&p.manifest.version()))
        })
        .map(|d| format!("{} {}", d.id, d.version))
        .collect()
}

/// Installed plugins that depend on `id`.
pub fn dependents(root: &Path, id: &str, app_version: &str) -> Vec<String> {
    list_installed(root, app_version, false)
        .into_iter()
        .flatten()
        .filter(|p| p.manifest.dependencies.iter().any(|d| d.id == id))
        .map(|p| p.manifest.id)
        .collect()
}

/// Install or update atomically. The previous version keeps working until the new one is fully
/// written and verified; on any failure the old installation is restored.
pub fn install(
    root: &Path,
    v: &ValidatedPlugin,
    source: InstallSource,
    app_version: &str,
) -> Result<InstalledPlugin, InstallError> {
    let missing = missing_dependencies(root, &v.manifest, app_version);
    if !missing.is_empty() {
        return Err(InstallError::Dependencies(missing.join(", ")));
    }
    let id = &v.manifest.id;
    let staging = root.join(".staging").join(format!("{id}-{}", nonce()));
    std::fs::create_dir_all(&staging).map_err(io)?;
    let result = (|| -> Result<(), InstallError> {
        for (path, bytes) in &v.archive.files {
            let dst = staging.join(path);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(io)?;
            }
            std::fs::write(&dst, bytes).map_err(io)?;
        }
        let record = InstallRecord {
            source,
            installed_at: now(),
            package_sha256: v.package_sha256.clone(),
        };
        std::fs::write(
            staging.join(RECORD_FILE),
            serde_json::to_vec_pretty(&record).map_err(io)?,
        )
        .map_err(io)?;
        // Verify what landed on disk before switching over.
        read_installed(&staging, app_version).map_err(InstallError::Io)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let target = root.join(id);
    let backup = root.join(".backup").join(format!("{id}-{}", nonce()));
    let had_old = target.exists();
    if had_old {
        std::fs::create_dir_all(backup.parent().unwrap_or(root)).map_err(io)?;
        if let Err(e) = std::fs::rename(&target, &backup) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(io(e));
        }
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        if had_old {
            let _ = std::fs::rename(&backup, &target); // roll back
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(io(e));
    }
    if had_old {
        let _ = std::fs::remove_dir_all(&backup);
    }
    let _ = std::fs::create_dir_all(data_dir(root, id));
    read_installed(&target, app_version).map_err(InstallError::Io)
}

/// Remove an installed plugin. Its private data is kept unless `remove_data`.
pub fn uninstall(root: &Path, id: &str, remove_data: bool) -> Result<(), InstallError> {
    if !crate::manifest::valid_id(id) {
        return Err(io("invalid id"));
    }
    let dir = root.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(io)?;
    }
    if remove_data {
        let _ = std::fs::remove_dir_all(data_dir(root, id));
    }
    Ok(())
}

pub fn app_version_parse(v: &str) -> Version {
    Version::parse(v).unwrap_or(Version::new(0, 0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Dependency, tests::sample};
    use crate::package::{build_package, tests::good_wasm, validate_plugin_package};
    use std::collections::BTreeMap;

    fn pkg(version: &str, deps: Vec<Dependency>, id: &str) -> ValidatedPlugin {
        let mut m = sample();
        m.version = version.into();
        m.dependencies = deps;
        m.id = id.into();
        let mut files = BTreeMap::new();
        files.insert("plugin.wasm".to_string(), good_wasm());
        validate_plugin_package(&build_package(m, &files).unwrap(), "0.1.0").unwrap()
    }

    fn side() -> InstallSource {
        InstallSource::Sideload {
            file_name: "x.emberplugin".into(),
        }
    }

    #[test]
    fn install_update_downgrade_uninstall() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let v1 = pkg("1.0.0", vec![], "com.test.fx");
        assert_eq!(plan(r, &v1, "0.1.0"), InstallPlan::Fresh);
        install(r, &v1, side(), "0.1.0").unwrap();
        std::fs::write(data_dir(r, "com.test.fx").join("storage.json"), b"{\"k\":1}").unwrap();
        assert_eq!(plan(r, &v1, "0.1.0"), InstallPlan::Reinstall);
        let v2 = pkg("1.1.0", vec![], "com.test.fx");
        assert_eq!(
            plan(r, &v2, "0.1.0"),
            InstallPlan::Update { from: "1.0.0".into() }
        );
        install(r, &v2, side(), "0.1.0").unwrap();
        assert_eq!(
            find_installed(r, "com.test.fx", "0.1.0")
                .unwrap()
                .manifest
                .version,
            "1.1.0"
        );
        assert!(
            data_dir(r, "com.test.fx").join("storage.json").exists(),
            "data survives update"
        );
        assert_eq!(
            plan(r, &v1, "0.1.0"),
            InstallPlan::Downgrade { from: "1.1.0".into() }
        );
        let listed = list_installed(r, "0.1.0", false);
        assert_eq!(listed.len(), 1);
        assert!(listed[0].is_ok());
        assert!(
            !r.join(".staging").read_dir().unwrap().any(|_| true),
            "staging cleaned"
        );
        uninstall(r, "com.test.fx", false).unwrap();
        assert!(find_installed(r, "com.test.fx", "0.1.0").is_none());
        assert!(data_dir(r, "com.test.fx").exists());
        assert!(uninstall(r, "../escape", true).is_err());
    }

    #[test]
    fn dependencies_enforced() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let child = pkg(
            "1.0.0",
            vec![Dependency {
                id: "com.test.base".into(),
                version: "^2".into(),
            }],
            "com.test.child",
        );
        assert!(matches!(
            install(r, &child, side(), "0.1.0"),
            Err(InstallError::Dependencies(_))
        ));
        install(r, &pkg("1.5.0", vec![], "com.test.base"), side(), "0.1.0").unwrap();
        assert!(
            install(r, &child, side(), "0.1.0").is_err(),
            "1.5 does not satisfy ^2"
        );
        install(r, &pkg("2.1.0", vec![], "com.test.base"), side(), "0.1.0").unwrap();
        install(r, &child, side(), "0.1.0").unwrap();
        assert_eq!(
            dependents(r, "com.test.base", "0.1.0"),
            vec!["com.test.child".to_string()]
        );
    }

    #[test]
    fn tampered_install_is_reported_not_loaded() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        install(r, &pkg("1.0.0", vec![], "com.test.fx"), side(), "0.1.0").unwrap();
        std::fs::write(r.join("com.test.fx").join("plugin.wasm"), b"\0asm tampered").unwrap();
        let listed = list_installed(r, "0.1.0", false);
        assert!(listed[0].as_ref().is_err_and(|(_, e)| e.contains("modified")));
    }
}
