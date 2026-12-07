//! Theme → egui style mapping, and the UI's own small config file (`ui.json`).

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Shadow, Stroke, Visuals,
};
use embersync_core::Rgb;
use embersync_theme::{Mode, Theme};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: String,
    pub reduce_motion: bool,
    /// The user declined the one-time RAM lighting setup prompt; don't ask again automatically.
    pub ram_setup_declined: bool,
    /// Sidebar shows icons only.
    pub nav_collapsed: bool,
    /// ARGB channel components per `device/zone` (name, LEDs); the total is sent as the LED count.
    pub components: std::collections::BTreeMap<String, Vec<(String, u16)>>,
    /// The first-run welcome was completed or skipped.
    pub welcomed: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: embersync_theme::DEFAULT_THEME.into(),
            reduce_motion: false,
            ram_setup_declined: false,
            nav_collapsed: false,
            components: Default::default(),
            welcomed: false,
        }
    }
}

impl UiConfig {
    pub fn load() -> Self {
        embersync_core::config::load_json(&embersync_core::paths::ui_config()).0
    }
    pub fn save(&self) {
        let _ = embersync_core::config::save_json(&embersync_core::paths::ui_config(), self);
    }
    /// Recovery path (`embersync.exe --reset-theme`, or the Settings page).
    pub fn reset_theme() {
        let mut c = Self::load();
        c.theme = embersync_theme::DEFAULT_THEME.into();
        c.save();
    }
}

pub fn c(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

pub fn ca(rgb: Rgb, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb.r, rgb.g, rgb.b, alpha)
}

/// Colours the custom-painted widgets need, derived from the active theme.
#[derive(Clone)]
pub struct Colors {
    pub bg: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub sidebar: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub accent3: Color32,
    pub border: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub radius: u8,
    pub gradient: bool,
    pub bg_gradient: Option<[Color32; 2]>,
    pub raw: Theme,
}

impl Colors {
    pub fn from_theme(t: &Theme) -> Self {
        let p = &t.palette;
        Self {
            bg: c(p.background),
            surface: c(p.surface),
            surface_alt: c(p.surface_alt),
            sidebar: c(p.sidebar),
            text: c(p.text),
            muted: c(p.text_muted),
            accent: c(p.accent),
            accent2: c(p.accent_2),
            accent3: c(p.accent_3),
            border: c(p.border),
            success: c(p.success),
            warning: c(p.warning),
            danger: c(p.danger),
            radius: t.components.corner_radius,
            gradient: t.components.accent_gradient,
            bg_gradient: t.background.gradient.map(|[a, b]| [c(a), c(b)]),
            raw: t.clone(),
        }
    }
}

pub fn apply(ctx: &egui::Context, theme: &Theme, assets: Option<&std::path::Path>) {
    let p = &theme.palette;
    let comp = &theme.components;
    let mut v = if theme.mode == Mode::Dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let r = CornerRadius::same(comp.corner_radius);
    let stroke = |col: Rgb| Stroke::new(comp.border_width, c(col));
    v.override_text_color = Some(c(p.text));
    v.panel_fill = c(p.background);
    v.window_fill = c(p.surface);
    v.window_stroke = stroke(p.border);
    v.window_corner_radius = CornerRadius::same(comp.corner_radius.saturating_add(4));
    v.menu_corner_radius = r;
    v.extreme_bg_color = c(p.surface_alt);
    v.faint_bg_color = c(p.surface_alt);
    v.hyperlink_color = c(p.accent);
    v.warn_fg_color = c(p.warning);
    v.error_fg_color = c(p.danger);
    v.selection.bg_fill = ca(p.accent, 90);
    v.selection.stroke = Stroke::new(1.0, c(p.accent));
    v.slider_trailing_fill = true;
    if !comp.shadows {
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
    }
    for (w, fill) in [
        (&mut v.widgets.noninteractive, p.surface),
        (&mut v.widgets.inactive, p.button),
        (&mut v.widgets.hovered, p.button),
        (&mut v.widgets.active, p.button),
    ] {
        w.bg_fill = c(fill);
        w.weak_bg_fill = c(fill);
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = stroke(p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c(p.text));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c(p.button_text));
    v.widgets.inactive.bg_stroke = stroke(p.border);
    v.widgets.hovered.bg_stroke = Stroke::new(comp.border_width.max(1.0), c(p.accent));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, c(p.button_text));
    v.widgets.active.bg_stroke = Stroke::new(comp.border_width.max(1.0), c(p.accent_2));
    v.widgets.active.fg_stroke = Stroke::new(2.0, c(p.button_text));
    // Pin egui to the theme's mode; otherwise egui follows the Windows light/dark setting and
    // silently swaps in its own default style for the other mode.
    let (pref, which) = if theme.mode == Mode::Dark {
        (egui::ThemePreference::Dark, egui::Theme::Dark)
    } else {
        (egui::ThemePreference::Light, egui::Theme::Light)
    };
    ctx.set_theme(pref);
    ctx.set_visuals_of(which, v);

    let scale = theme.typography.scale;
    let spacing = comp.spacing;
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 8.0) * spacing;
        s.spacing.button_padding = egui::vec2(14.0, 7.0) * spacing;
        s.spacing.interact_size.y = 30.0 * spacing;
        s.spacing.combo_height = 320.0;
        s.spacing.slider_width = 220.0;
        for (style, size) in [
            (egui::TextStyle::Small, 11.0),
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Heading, 22.0),
            (egui::TextStyle::Monospace, 13.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size * scale;
            }
        }
    });

    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Native Windows typography: Segoe UI for body text, Semibold/Bold for headings. Loaded from
    // the system at runtime (not bundled). If missing, the named families fall back to egui's font.
    let fallback: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut load = |key: &str, file: &str| -> bool {
        match std::fs::read(std::path::Path::new(&windir).join("Fonts").join(file)) {
            Ok(b) => {
                fonts
                    .font_data
                    .insert(key.into(), Arc::new(FontData::from_owned(b)));
                true
            }
            Err(_) => false,
        }
    };
    let regular = load("segoe", "segoeui.ttf");
    let semibold = load("segoe-sb", "seguisb.ttf");
    let bold = load("segoe-b", "segoeuib.ttf");
    if regular && let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.insert(0, "segoe".into());
    }
    let family = |first: Option<&str>| -> Vec<String> {
        first
            .map(|s| s.to_string())
            .into_iter()
            .chain(fallback.iter().cloned())
            .collect()
    };
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        family(semibold.then_some("segoe-sb").or(regular.then_some("segoe"))),
    );
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        family(bold.then_some("segoe-b").or(semibold.then_some("segoe-sb"))),
    );
    if let (Some(font), Some(dir)) = (&theme.typography.font, assets) {
        // Theme fonts are size-limited by the package validator; parsing happens in egui's font
        // loader (pure Rust). A font that fails to load falls back to the default.
        if let Ok(bytes) = std::fs::read(dir.join(font)) {
            fonts
                .font_data
                .insert("theme".into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
                f.insert(0, "theme".into());
            }
        }
    }
    ctx.set_fonts(fonts);
}
