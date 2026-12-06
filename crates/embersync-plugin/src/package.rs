//! `.emberplugin` / `.embertheme` packages: zip archives validated entirely in memory before
//! anything touches the plugins folder. Nothing in a package is ever executed during validation.

use crate::manifest::{ABI_VERSION, MANIFEST_FILE, Manifest, ManifestError};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("not a valid package archive: {0}")]
    Archive(String),
    #[error("package too large: {0}")]
    TooLarge(String),
    #[error("unsafe file name in package: '{0}'")]
    UnsafePath(String),
    #[error("file type not allowed in package: '{0}'")]
    ForbiddenFile(String),
    #[error("package is missing {0}")]
    Missing(String),
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("integrity check failed for '{0}' (file was modified or corrupted)")]
    Integrity(String),
    #[error("file '{0}' is not listed in the manifest")]
    Unlisted(String),
    #[error("invalid WebAssembly module: {0}")]
    Wasm(String),
    #[error("i/o error: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_package: usize,
    pub max_total: u64,
    pub max_file: u64,
    pub max_entries: usize,
    pub allowed_ext: &'static [&'static str],
}

pub const PLUGIN_LIMITS: Limits = Limits {
    max_package: 20 * 1024 * 1024,
    max_total: 48 * 1024 * 1024,
    max_file: 32 * 1024 * 1024,
    max_entries: 128,
    allowed_ext: &["json", "wasm", "md", "txt", "png", "jpg", "jpeg", "webp"],
};

/// In-memory, validated archive contents (paths use `/`).
#[derive(Debug, Clone, Default)]
pub struct Archive {
    pub files: BTreeMap<String, Vec<u8>>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// A relative path that cannot escape its folder on Windows or Unix.
pub fn safe_relative_path(p: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
        "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    if p.is_empty() || p.len() > 200 || p.starts_with('/') || p.contains('\\') || p.contains(':') {
        return false;
    }
    let segs: Vec<&str> = p.split('/').collect();
    if segs.len() > 8 {
        return false;
    }
    segs.iter().all(|s| {
        !s.is_empty()
            && *s != "."
            && *s != ".."
            && !s.ends_with('.')
            && !s.ends_with(' ')
            && !s.chars().any(|c| c.is_control() || "<>\"|?*".contains(c))
            && !RESERVED.contains(&s.split('.').next().unwrap_or("").to_ascii_lowercase().as_str())
    })
}

fn ext_allowed(name: &str, limits: &Limits) -> bool {
    name.rsplit_once('.')
        .map(|(_, e)| limits.allowed_ext.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Read and structurally validate a zip archive from memory.
pub fn read_archive(bytes: &[u8], limits: &Limits) -> Result<Archive, PackageError> {
    if bytes.len() > limits.max_package {
        return Err(PackageError::TooLarge(format!(
            "{} bytes > {}",
            bytes.len(),
            limits.max_package
        )));
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| PackageError::Archive(e.to_string()))?;
    if zip.len() > limits.max_entries {
        return Err(PackageError::TooLarge(format!("{} entries", zip.len())));
    }
    let mut out = Archive::default();
    let mut total = 0u64;
    let mut lower_names = HashSet::new();
    for i in 0..zip.len() {
        let mut f = zip
            .by_index(i)
            .map_err(|e| PackageError::Archive(e.to_string()))?;
        let name = f
            .name()
            .map_err(|e| PackageError::Archive(e.to_string()))?
            .to_string();
        if f.is_dir() {
            if !safe_relative_path(name.trim_end_matches('/')) {
                return Err(PackageError::UnsafePath(name));
            }
            continue;
        }
        if !safe_relative_path(&name) {
            return Err(PackageError::UnsafePath(name));
        }
        if let Some(mode) = f.unix_mode()
            && mode & 0o170000 == 0o120000
        {
            return Err(PackageError::UnsafePath(format!("{name} (symlink)")));
        }
        if !ext_allowed(&name, limits) {
            return Err(PackageError::ForbiddenFile(name));
        }
        if !lower_names.insert(name.to_ascii_lowercase()) {
            return Err(PackageError::UnsafePath(format!("{name} (duplicate)")));
        }
        // Declared sizes can lie: enforce limits on the bytes actually decompressed.
        let mut buf = Vec::new();
        let read = (&mut f)
            .take(limits.max_file + 1)
            .read_to_end(&mut buf)
            .map_err(|e| PackageError::Archive(e.to_string()))? as u64;
        if read > limits.max_file {
            return Err(PackageError::TooLarge(format!(
                "{name} is larger than {} bytes",
                limits.max_file
            )));
        }
        total += read;
        if total > limits.max_total {
            return Err(PackageError::TooLarge("total uncompressed size".into()));
        }
        out.files.insert(name, buf);
    }
    Ok(out)
}

/// Read an unpacked developer folder into an [`Archive`] with the same rules as a package.
pub fn read_dir(dir: &Path, limits: &Limits) -> Result<Archive, PackageError> {
    let mut out = Archive::default();
    let mut total = 0u64;
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>, depth: usize) -> std::io::Result<()> {
        if depth > 8 {
            return Ok(());
        }
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let ft = e.file_type()?;
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name == "target"
                || name.starts_with('.')
                || name == "src"
                || name == "Cargo.toml"
                || name == "Cargo.lock"
            {
                continue; // developer folders: skip build files
            }
            if ft.is_dir() {
                walk(&p, out, depth + 1)?;
            } else {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut paths = Vec::new();
    walk(dir, &mut paths, 0).map_err(|e| PackageError::Io(e.to_string()))?;
    for p in paths {
        let rel = p
            .strip_prefix(dir)
            .map_err(|e| PackageError::Io(e.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        if !safe_relative_path(&rel) {
            return Err(PackageError::UnsafePath(rel));
        }
        if !ext_allowed(&rel, limits) {
            continue; // dev folders may contain other files; they are simply not part of the plugin
        }
        let bytes = std::fs::read(&p).map_err(|e| PackageError::Io(e.to_string()))?;
        total += bytes.len() as u64;
        if bytes.len() as u64 > limits.max_file || total > limits.max_total {
            return Err(PackageError::TooLarge(rel));
        }
        out.files.insert(rel, bytes);
    }
    if out.files.len() > limits.max_entries {
        return Err(PackageError::TooLarge("too many files".into()));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ValidatedPlugin {
    pub manifest: Manifest,
    pub archive: Archive,
    /// SHA-256 of the package file (empty for developer folders).
    pub package_sha256: String,
}

const REQUIRED_EXPORTS: [&str; 5] = [
    "ember_abi_version",
    "ember_alloc",
    "ember_effect_create",
    "ember_effect_render",
    "ember_effect_destroy",
];
pub const HOST_IMPORTS: [&str; 7] = [
    "log",
    "audio_level",
    "audio_bands",
    "sensor",
    "screen_sample",
    "storage_get",
    "storage_set",
];

/// Statically validate the module: parse + validate with wasmi, check the ABI surface, and make
/// sure it only imports EmberSync host functions (no WASI, no anything else).
pub fn validate_wasm(bytes: &[u8]) -> Result<(), PackageError> {
    let engine = wasmi::Engine::default();
    let module = wasmi::Module::new(&engine, bytes).map_err(|e| PackageError::Wasm(e.to_string()))?;
    for imp in module.imports() {
        if imp.module() != "ember" || !HOST_IMPORTS.contains(&imp.name()) {
            return Err(PackageError::Wasm(format!(
                "imports '{}.{}', which EmberSync does not provide",
                imp.module(),
                imp.name()
            )));
        }
    }
    let exports: HashSet<&str> = module.exports().map(|e| e.name()).collect();
    if !exports.contains("memory") {
        return Err(PackageError::Wasm("does not export its memory".into()));
    }
    for r in REQUIRED_EXPORTS {
        if !exports.contains(r) {
            return Err(PackageError::Wasm(format!(
                "missing export '{r}' (built with the EmberSync SDK ABI v{ABI_VERSION}?)"
            )));
        }
    }
    Ok(())
}

/// Validate manifest ↔ files ↔ WASM consistency.
pub fn validate_contents(
    archive: Archive,
    app_version: &str,
    package_sha256: String,
) -> Result<ValidatedPlugin, PackageError> {
    let manifest_bytes = archive
        .files
        .get(MANIFEST_FILE)
        .ok_or_else(|| PackageError::Missing(MANIFEST_FILE.into()))?;
    let manifest = Manifest::parse(manifest_bytes)?;
    manifest.validate(app_version)?;
    for (path, bytes) in &archive.files {
        if path == MANIFEST_FILE {
            continue;
        }
        let expected = manifest
            .files
            .get(path)
            .ok_or_else(|| PackageError::Unlisted(path.clone()))?;
        if !sha256_hex(bytes).eq_ignore_ascii_case(expected) {
            return Err(PackageError::Integrity(path.clone()));
        }
    }
    for path in manifest.files.keys() {
        if !archive.files.contains_key(path) {
            return Err(PackageError::Missing(path.clone()));
        }
    }
    validate_wasm(&archive.files[&manifest.entry])?;
    Ok(ValidatedPlugin {
        manifest,
        archive,
        package_sha256,
    })
}

pub fn validate_plugin_package(bytes: &[u8], app_version: &str) -> Result<ValidatedPlugin, PackageError> {
    let archive = read_archive(bytes, &PLUGIN_LIMITS)?;
    validate_contents(archive, app_version, sha256_hex(bytes))
}

pub fn validate_plugin_dir(dir: &Path, app_version: &str) -> Result<ValidatedPlugin, PackageError> {
    let archive = read_dir(dir, &PLUGIN_LIMITS)?;
    validate_contents(archive, app_version, String::new())
}

/// Build a package from loose files: fills in `files` hashes in the manifest and zips everything.
/// Used by `ember-dev pack` and the tests.
pub fn build_package(
    mut manifest: Manifest,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, PackageError> {
    manifest.files = files.iter().map(|(k, v)| (k.clone(), sha256_hex(v))).collect();
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| PackageError::Io(e.to_string()))?;
    write_zip(
        std::iter::once((MANIFEST_FILE, manifest_json.as_slice()))
            .chain(files.iter().map(|(k, v)| (k.as_str(), v.as_slice()))),
    )
}

pub fn write_zip<'a>(entries: impl Iterator<Item = (&'a str, &'a [u8])>) -> Result<Vec<u8>, PackageError> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        zw.start_file(name, opts)
            .map_err(|e| PackageError::Archive(e.to_string()))?;
        zw.write_all(data).map_err(|e| PackageError::Io(e.to_string()))?;
    }
    let cur = zw.finish().map_err(|e| PackageError::Archive(e.to_string()))?;
    Ok(cur.into_inner())
}

/// Extract a single file (matched by file name, any folder) from a zip already verified by checksum.
pub fn extract_one(bytes: &[u8], file_name: &str, max: u64) -> Result<Vec<u8>, PackageError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| PackageError::Archive(e.to_string()))?;
    for i in 0..zip.len() {
        let mut f = zip
            .by_index(i)
            .map_err(|e| PackageError::Archive(e.to_string()))?;
        let name = f
            .name()
            .map_err(|e| PackageError::Archive(e.to_string()))?
            .to_string();
        if name.rsplit('/').next() == Some(file_name) && !f.is_dir() {
            let mut buf = Vec::new();
            (&mut f)
                .take(max + 1)
                .read_to_end(&mut buf)
                .map_err(|e| PackageError::Archive(e.to_string()))?;
            if buf.len() as u64 > max {
                return Err(PackageError::TooLarge(file_name.into()));
            }
            return Ok(buf);
        }
    }
    Err(PackageError::Missing(file_name.into()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::manifest::tests::sample;

    /// Minimal valid guest module (WAT) implementing ABI v1 with a solid-colour effect.
    pub const GOOD_WAT: &str = r#"(module
        (memory (export "memory") 2)
        (global $heap (mut i32) (i32.const 1024))
        (func (export "ember_abi_version") (result i32) i32.const 1)
        (func (export "ember_alloc") (param $n i32) (result i32)
            (local $p i32) global.get $heap local.set $p
            global.get $heap local.get $n i32.add global.set $heap local.get $p)
        (func (export "ember_effect_create") (param i32 i32 i32) (result i32) i32.const 0)
        (func (export "ember_effect_destroy") (param i32))
        (func (export "ember_effect_animated") (param i32) (result i32) i32.const 1)
        (func (export "ember_effect_render") (param $h i32) (param $t f32) (param $dt f32) (param $pos i32) (param $n i32) (param $out i32)
            (local $i i32)
            (block $done (loop $l
                local.get $i local.get $n i32.ge_u br_if $done
                local.get $out local.get $i i32.const 3 i32.mul i32.add i32.const 255 i32.store8
                local.get $i i32.const 1 i32.add local.set $i
                br $l)))
    )"#;

    pub fn good_wasm() -> Vec<u8> {
        wat::parse_str(GOOD_WAT).unwrap()
    }

    pub fn good_package() -> Vec<u8> {
        let mut files = BTreeMap::new();
        files.insert("plugin.wasm".to_string(), good_wasm());
        files.insert("CHANGELOG.md".to_string(), b"# 1.2.0\n- first".to_vec());
        let mut m = sample();
        m.changelog = "CHANGELOG.md".into();
        build_package(m, &files).unwrap()
    }

    #[test]
    fn valid_package_passes() {
        let v = validate_plugin_package(&good_package(), "0.1.0").unwrap();
        assert_eq!(v.manifest.id, "io.github.alice.aurora");
        assert_eq!(v.package_sha256.len(), 64);
    }

    #[test]
    fn path_rules() {
        for bad in [
            "../x.wasm",
            "/abs.wasm",
            "a/../../b",
            "C:/x",
            "a\\b",
            "con.txt",
            "x/NUL",
            "a./b",
            "",
            "a//b",
            "x?.md",
        ] {
            assert!(!safe_relative_path(bad), "{bad}");
        }
        for ok in ["plugin.wasm", "assets/preview.png", "docs/a-b_c.md"] {
            assert!(safe_relative_path(ok), "{ok}");
        }
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        write_zip(entries.iter().map(|(a, b)| (*a, *b))).unwrap()
    }

    #[test]
    fn rejects_traversal_and_executables() {
        let z = zip_of(&[("../../evil.json", b"{}")]);
        assert!(matches!(
            read_archive(&z, &PLUGIN_LIMITS),
            Err(PackageError::UnsafePath(_))
        ));
        let z = zip_of(&[("run.exe", b"MZ")]);
        assert!(matches!(
            read_archive(&z, &PLUGIN_LIMITS),
            Err(PackageError::ForbiddenFile(_))
        ));
        let z = zip_of(&[("payload.dll", b"MZ")]);
        assert!(matches!(
            read_archive(&z, &PLUGIN_LIMITS),
            Err(PackageError::ForbiddenFile(_))
        ));
        let z = zip_of(&[("a.md", b"x"), ("A.md", b"y")]);
        assert!(matches!(
            read_archive(&z, &PLUGIN_LIMITS),
            Err(PackageError::UnsafePath(_))
        ));
    }

    #[test]
    fn rejects_zip_bomb() {
        let big = vec![0u8; 40 * 1024 * 1024]; // compresses to ~40 KB
        let z = zip_of(&[("bomb.md", &big)]);
        assert!(z.len() < 1024 * 1024);
        assert!(matches!(
            read_archive(&z, &PLUGIN_LIMITS),
            Err(PackageError::TooLarge(_))
        ));
    }

    #[test]
    fn rejects_garbage_and_oversize() {
        assert!(matches!(
            read_archive(b"not a zip", &PLUGIN_LIMITS),
            Err(PackageError::Archive(_))
        ));
        let huge = vec![0u8; PLUGIN_LIMITS.max_package + 1];
        assert!(matches!(
            read_archive(&huge, &PLUGIN_LIMITS),
            Err(PackageError::TooLarge(_))
        ));
    }

    #[test]
    fn detects_tampering() {
        // Rebuild with a modified wasm but the original manifest hashes.
        let v = validate_plugin_package(&good_package(), "0.1.0").unwrap();
        let mut archive = v.archive.clone();
        archive.files.get_mut("CHANGELOG.md").unwrap().push(b'!');
        assert!(matches!(
            validate_contents(archive, "0.1.0", String::new()),
            Err(PackageError::Integrity(_))
        ));
        let mut archive = v.archive.clone();
        archive.files.insert("extra.md".into(), b"sneaky".to_vec());
        assert!(matches!(
            validate_contents(archive, "0.1.0", String::new()),
            Err(PackageError::Unlisted(_))
        ));
    }

    #[test]
    fn wasm_import_and_export_rules() {
        assert!(validate_wasm(&good_wasm()).is_ok());
        let wasi = wat::parse_str(GOOD_WAT.replacen(
            "(memory",
            r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))) (memory"#,
            1,
        ))
        .unwrap();
        assert!(matches!(validate_wasm(&wasi), Err(PackageError::Wasm(_))));
        let missing = wat::parse_str(r#"(module (memory (export "memory") 1))"#).unwrap();
        assert!(matches!(validate_wasm(&missing), Err(PackageError::Wasm(_))));
        assert!(matches!(
            validate_wasm(b"\0asm garbage"),
            Err(PackageError::Wasm(_))
        ));
    }
}
