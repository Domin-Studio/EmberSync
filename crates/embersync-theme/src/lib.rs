//! EmberSync themes: a declarative `ember-theme.json` (colours, typography scale, component
//! styling, optional background image/font). Themes are data only — there is no way for a theme
//! to run code. Validation enforces readable contrast so a theme cannot make the UI unusable, and
//! the UI keeps a "revert in 15 s" confirmation plus a tray/command-line reset as recovery.

use embersync_core::Rgb;
use embersync_plugin::package::{
    Archive, Limits, PackageError, read_archive, safe_relative_path, sha256_hex,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const THEME_FILE: &str = "ember-theme.json";
pub const DEFAULT_THEME: &str = "ember-dark";

pub const THEME_LIMITS: Limits = Limits {
    max_package: 12 * 1024 * 1024,
    max_total: 16 * 1024 * 1024,
    max_file: 6 * 1024 * 1024,
    max_entries: 32,
    allowed_ext: &["json", "md", "txt", "png", "jpg", "jpeg", "ttf", "otf"],
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    pub background: Rgb,
    pub surface: Rgb,
    pub surface_alt: Rgb,
    pub sidebar: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub accent_2: Rgb,
    pub accent_3: Rgb,
    pub border: Rgb,
    pub button: Rgb,
    pub button_text: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Typography {
    /// Global text scale, 0.8..=1.4.
    pub scale: f32,
    /// Optional `.ttf`/`.otf` inside the theme package used for body text.
    pub font: Option<String>,
    /// Use the bundled monospace font for numbers/values.
    pub monospace_values: bool,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            scale: 1.0,
            font: None,
            monospace_values: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Components {
    /// Corner radius in points, 0..=16.
    pub corner_radius: u8,
    /// Border/stroke width, 0.0..=3.0.
    pub border_width: f32,
    /// Spacing multiplier, 0.75..=1.5.
    pub spacing: f32,
    /// Draw the sidebar selection and primary buttons with an accent gradient strip.
    pub accent_gradient: bool,
    /// Subtle shadows on popups/windows.
    pub shadows: bool,
}

impl Default for Components {
    fn default() -> Self {
        Self {
            corner_radius: 8,
            border_width: 1.0,
            spacing: 1.0,
            accent_gradient: true,
            shadows: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    /// Two-stop vertical gradient behind the content area.
    pub gradient: Option<[Rgb; 2]>,
    /// `.png`/`.jpg` inside the theme package.
    pub image: Option<String>,
    /// Opacity of the image over the background colour, 0..=1.
    pub image_opacity: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub min_embersync: String,
    pub mode: Mode,
    pub palette: Palette,
    #[serde(default)]
    pub typography: Typography,
    #[serde(default)]
    pub components: Components,
    #[serde(default)]
    pub background: Background,
    /// Preview image inside the package (shown in the marketplace/installed lists).
    #[serde(default)]
    pub preview: Option<String>,
    #[serde(default)]
    pub repository: String,
    /// SHA-256 of every other file in the package.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("theme is not valid JSON: {0}")]
    Json(String),
    #[error("invalid theme field '{0}': {1}")]
    Field(&'static str, String),
    #[error("unreadable colours: {0}")]
    Contrast(String),
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("i/o error: {0}")]
    Io(String),
}

/// Minimum WCAG contrast ratios enforced for themes.
pub const MIN_TEXT_CONTRAST: f32 = 4.5;
pub const MIN_MUTED_CONTRAST: f32 = 3.0;
pub const MIN_BUTTON_CONTRAST: f32 = 3.0;

impl Theme {
    pub fn parse(bytes: &[u8]) -> Result<Self, ThemeError> {
        if bytes.len() > 128 * 1024 {
            return Err(ThemeError::Field("file", "larger than 128 KiB".into()));
        }
        serde_json::from_slice(bytes).map_err(|e| ThemeError::Json(e.to_string()))
    }

    pub fn validate(&self, app_version: &str) -> Result<(), ThemeError> {
        let f = |name: &'static str, msg: &str| Err(ThemeError::Field(name, msg.into()));
        if self.schema != 1 {
            return f("schema", "unsupported schema");
        }
        if !embersync_plugin::manifest::valid_id(&self.id) {
            return f("id", "lowercase letters, digits, dots and dashes");
        }
        for (name, v, max) in [("name", &self.name, 48), ("author", &self.author, 64)] {
            if v.trim().is_empty() || v.chars().count() > max || v.chars().any(char::is_control) {
                return f(name, "empty, too long or contains control characters");
            }
        }
        if self.description.chars().count() > 600 {
            return f("description", "too long");
        }
        Version::parse(&self.version).map_err(|e| ThemeError::Field("version", e.to_string()))?;
        let min = Version::parse(&self.min_embersync)
            .map_err(|e| ThemeError::Field("min_embersync", e.to_string()))?;
        if min > Version::parse(app_version).unwrap_or(Version::new(0, 0, 0)) {
            return f("min_embersync", "theme needs a newer EmberSync");
        }
        let t = &self.typography;
        if !(0.8..=1.4).contains(&t.scale) {
            return f("typography.scale", "must be 0.8..=1.4");
        }
        let c = &self.components;
        if c.corner_radius > 16
            || !(0.0..=3.0).contains(&c.border_width)
            || !(0.75..=1.5).contains(&c.spacing)
        {
            return f(
                "components",
                "corner_radius 0..=16, border_width 0..=3, spacing 0.75..=1.5",
            );
        }
        if !(0.0..=1.0).contains(&self.background.image_opacity) {
            return f("background.image_opacity", "must be 0..=1");
        }
        let p = &self.palette;
        let checks = [
            ("text on background", p.text, p.background, MIN_TEXT_CONTRAST),
            ("text on surface", p.text, p.surface, MIN_TEXT_CONTRAST),
            ("text on sidebar", p.text, p.sidebar, MIN_TEXT_CONTRAST),
            (
                "muted text on surface",
                p.text_muted,
                p.surface,
                MIN_MUTED_CONTRAST,
            ),
            (
                "button text on button",
                p.button_text,
                p.button,
                MIN_BUTTON_CONTRAST,
            ),
        ];
        for (what, fg, bg, min) in checks {
            let r = fg.contrast_ratio(bg);
            if r < min {
                return Err(ThemeError::Contrast(format!("{what}: {r:.2}:1 (needs {min}:1)")));
            }
        }
        for asset in [&t.font, &self.background.image, &self.preview]
            .into_iter()
            .flatten()
        {
            if !safe_relative_path(asset) || !self.files.contains_key(asset) {
                return Err(ThemeError::Field(
                    "assets",
                    format!("'{asset}' must be a file listed in 'files'"),
                ));
            }
        }
        if let Some(font) = &t.font
            && !(font.ends_with(".ttf") || font.ends_with(".otf"))
        {
            return f("typography.font", "must be .ttf or .otf");
        }
        for (path, hash) in &self.files {
            if !safe_relative_path(path) || hash.len() != 64 {
                return Err(ThemeError::Field("files", path.clone()));
            }
        }
        if !self.repository.is_empty() && !self.repository.starts_with("https://") {
            return f("repository", "must be https://");
        }
        Ok(())
    }
}

/// Built-in example themes (also shipped as JSON in `/themes` for theme authors to copy).
pub fn builtin() -> Vec<Theme> {
    [
        include_str!("../../../themes/ember-dark.json"),
        include_str!("../../../themes/ember-light.json"),
        include_str!("../../../themes/cyberpunk.json"),
        include_str!("../../../themes/midnight.json"),
        include_str!("../../../themes/minimal.json"),
        include_str!("../../../themes/rgb-neon.json"),
        include_str!("../../../themes/high-contrast.json"),
        include_str!("../../../themes/colour-blind.json"),
    ]
    .iter()
    .filter_map(|s| serde_json::from_str(s).ok())
    .collect()
}

#[derive(Debug, Clone)]
pub struct InstalledTheme {
    pub theme: Theme,
    /// `None` for built-ins.
    pub dir: Option<PathBuf>,
}

/// Validate a `.embertheme` package fully in memory.
pub fn validate_package(bytes: &[u8], app_version: &str) -> Result<(Theme, Archive), ThemeError> {
    let archive = read_archive(bytes, &THEME_LIMITS)?;
    validate_archive(archive, app_version)
}

fn validate_archive(archive: Archive, app_version: &str) -> Result<(Theme, Archive), ThemeError> {
    let raw = archive
        .files
        .get(THEME_FILE)
        .ok_or_else(|| PackageError::Missing(THEME_FILE.into()))?;
    let theme = Theme::parse(raw)?;
    theme.validate(app_version)?;
    for (path, bytes) in &archive.files {
        if path == THEME_FILE {
            continue;
        }
        let want = theme
            .files
            .get(path)
            .ok_or_else(|| PackageError::Unlisted(path.clone()))?;
        if !sha256_hex(bytes).eq_ignore_ascii_case(want) {
            return Err(PackageError::Integrity(path.clone()).into());
        }
    }
    for p in theme.files.keys() {
        if !archive.files.contains_key(p) {
            return Err(PackageError::Missing(p.clone()).into());
        }
    }
    Ok((theme, archive))
}

/// A bare `ember-theme.json` (no assets) can be imported directly.
pub fn validate_json(bytes: &[u8], app_version: &str) -> Result<Theme, ThemeError> {
    let t = Theme::parse(bytes)?;
    if !t.files.is_empty() {
        return Err(ThemeError::Field(
            "files",
            "a bare JSON theme cannot reference asset files; import the .embertheme package".into(),
        ));
    }
    t.validate(app_version)?;
    Ok(t)
}

/// Install (or update) a theme into `root/<id>/`, atomically.
pub fn install(root: &Path, theme: &Theme, archive: &Archive) -> Result<PathBuf, ThemeError> {
    let io = |e: std::io::Error| ThemeError::Io(e.to_string());
    if builtin().iter().any(|b| b.id == theme.id) {
        return Err(ThemeError::Field("id", "conflicts with a built-in theme".into()));
    }
    let staging = root.join(".staging").join(&theme.id);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(io)?;
    for (p, b) in &archive.files {
        let dst = staging.join(p);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(dst, b).map_err(io)?;
    }
    let target = root.join(&theme.id);
    let backup = root.join(".backup").join(&theme.id);
    let _ = std::fs::remove_dir_all(&backup);
    if target.exists() {
        std::fs::create_dir_all(backup.parent().unwrap_or(root)).map_err(io)?;
        std::fs::rename(&target, &backup).map_err(io)?;
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        let _ = std::fs::rename(&backup, &target);
        return Err(io(e));
    }
    let _ = std::fs::remove_dir_all(&backup);
    Ok(target)
}

pub fn install_json(root: &Path, theme: &Theme) -> Result<PathBuf, ThemeError> {
    let mut a = Archive::default();
    a.files.insert(
        THEME_FILE.into(),
        serde_json::to_vec_pretty(theme).map_err(|e| ThemeError::Io(e.to_string()))?,
    );
    install(root, theme, &a)
}

pub fn uninstall(root: &Path, id: &str) -> Result<(), ThemeError> {
    if !embersync_plugin::manifest::valid_id(id) || builtin().iter().any(|b| b.id == id) {
        return Err(ThemeError::Field("id", "cannot remove".into()));
    }
    let _ = std::fs::remove_dir_all(root.join(id));
    Ok(())
}

/// Built-ins followed by valid installed themes. Invalid installed themes are skipped and reported.
pub fn list(root: &Path, app_version: &str) -> (Vec<InstalledTheme>, Vec<String>) {
    let mut out: Vec<InstalledTheme> = builtin()
        .into_iter()
        .map(|theme| InstalledTheme { theme, dir: None })
        .collect();
    let mut errors = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        let mut dirs: Vec<_> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .collect();
        dirs.sort_by_key(|e| e.file_name());
        for d in dirs {
            if d.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let res = embersync_plugin::package::read_dir(&d.path(), &THEME_LIMITS)
                .map_err(ThemeError::from)
                .and_then(|a| validate_archive(a, app_version));
            match res {
                Ok((theme, _)) => out.push(InstalledTheme {
                    theme,
                    dir: Some(d.path()),
                }),
                Err(e) => errors.push(format!("{}: {e}", d.file_name().to_string_lossy())),
            }
        }
    }
    (out, errors)
}

/// Export a theme as a shareable `.embertheme` package (assets read from `dir`, hashes refreshed).
pub fn export(theme: &Theme, dir: Option<&Path>) -> Result<Vec<u8>, ThemeError> {
    let mut t = theme.clone();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for asset in [&t.typography.font, &t.background.image, &t.preview]
        .into_iter()
        .flatten()
    {
        let d = dir.ok_or_else(|| ThemeError::Field("assets", "theme assets not found".into()))?;
        files.insert(
            asset.clone(),
            std::fs::read(d.join(asset)).map_err(|e| ThemeError::Io(e.to_string()))?,
        );
    }
    t.files = files.iter().map(|(k, v)| (k.clone(), sha256_hex(v))).collect();
    let json = serde_json::to_vec_pretty(&t).map_err(|e| ThemeError::Io(e.to_string()))?;
    Ok(embersync_plugin::package::write_zip(
        std::iter::once((THEME_FILE, json.as_slice()))
            .chain(files.iter().map(|(k, v)| (k.as_str(), v.as_slice()))),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtins_parse_and_validate() {
        let b = builtin();
        assert_eq!(b.len(), 8, "a built-in theme failed to parse");
        for t in &b {
            t.validate("0.1.0").unwrap_or_else(|e| panic!("{}: {e}", t.id));
        }
        assert!(b.iter().any(|t| t.id == DEFAULT_THEME));
        assert!(b.iter().any(|t| t.mode == Mode::Light));
    }

    #[test]
    fn official_marketplace_themes_validate() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/official");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            if !path.is_dir() {
                continue; // README.md
            }
            let bytes = std::fs::read(path.join(THEME_FILE)).unwrap();
            let t = validate_json(&bytes, "0.1.0").unwrap_or_else(|e| panic!("{e}"));
            assert!(t.id.starts_with("studio.domin."), "{}", t.id);
            let pkg = export(&t, None).unwrap();
            validate_package(&pkg, "0.1.0").unwrap();
            n += 1;
        }
        assert!(n >= 8);
    }

    #[test]
    fn unreadable_theme_rejected() {
        let mut t = builtin()[0].clone();
        t.palette.text = t.palette.background;
        assert!(matches!(t.validate("0.1.0"), Err(ThemeError::Contrast(_))));
    }

    #[test]
    fn bad_values_rejected() {
        let base = builtin()[0].clone();
        let mut t = base.clone();
        t.typography.scale = 5.0;
        assert!(t.validate("0.1.0").is_err());
        let mut t = base.clone();
        t.background.image = Some("../../x.png".into());
        assert!(t.validate("0.1.0").is_err());
        let mut t = base.clone();
        t.typography.font = Some("font.exe".into());
        t.files.insert("font.exe".into(), "a".repeat(64));
        assert!(t.validate("0.1.0").is_err());
    }

    #[test]
    fn export_import_roundtrip_and_install() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = builtin()[2].clone();
        t.id = "com.test.mytheme".into();
        t.name = "Mine".into();
        let pkg = export(&t, None).unwrap();
        let (back, archive) = validate_package(&pkg, "0.1.0").unwrap();
        assert_eq!(back.palette, t.palette);
        install(dir.path(), &back, &archive).unwrap();
        let (list, errs) = list(dir.path(), "0.1.0");
        assert!(errs.is_empty(), "{errs:?}");
        assert!(
            list.iter()
                .any(|i| i.theme.id == "com.test.mytheme" && i.dir.is_some())
        );
        uninstall(dir.path(), "com.test.mytheme").unwrap();
        assert!(
            uninstall(dir.path(), DEFAULT_THEME).is_err(),
            "built-ins cannot be removed"
        );
    }

    #[test]
    fn cannot_shadow_builtin() {
        let dir = tempfile::tempdir().unwrap();
        let t = builtin()[0].clone();
        assert!(install_json(dir.path(), &t).is_err());
    }

    #[test]
    fn executable_files_rejected_in_package() {
        let pkg = embersync_plugin::package::write_zip(
            [
                ("ember-theme.json", b"{}".as_slice()),
                ("evil.dll", b"MZ".as_slice()),
            ]
            .into_iter(),
        )
        .unwrap();
        assert!(validate_package(&pkg, "0.1.0").is_err());
    }
}
