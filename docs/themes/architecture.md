# Theme engine

Crate: `crates/embersync-theme` (format, validation, packages, built-ins). Applied to egui in
`crates/embersync-app/src/style.rs`.

## Design

- **Data only.** A theme is `ember-theme.json` plus optional font, background image and preview.
  There's no scripting, no CSS, no HTML. Nothing in a theme can execute.
- **Readable by construction.** Validation enforces WCAG contrast: text on background, surface and
  sidebar ≥ 4.5:1; muted text ≥ 3:1; button text on button ≥ 3:1. Numeric fields are range-limited
  (text scale 0.8–1.4, corner radius 0–16, border 0–3, spacing 0.75–1.5).
- **Cheap.** A theme is applied once (egui visuals, spacing, fonts); there is no per-frame cost.
  Only the active theme is loaded; others are listed from their manifests.
- **Native look.** Body text uses Segoe UI and Segoe UI Semibold from Windows; a theme can override
  the body font with its own `.ttf`/`.otf`. The window title bar is coloured to the theme through DWM.

## Lifecycle

1. List: built-ins (compiled in from `/themes/*.json`) + every valid folder in
   `%APPDATA%\EmberSync\themes\`. Invalid folders are skipped and reported in Settings.
2. Apply: built-ins apply immediately. Installed themes start a **15-second trial** — the
   *Keep this theme?* dialog reverts automatically unless confirmed.
3. Recovery: *Settings → Reset to Ember Dark*, or start `embersync.exe --reset-theme`.
4. Install/update: package validated in memory, staged, swapped atomically. A theme can't reuse a
   built-in ID.
5. Export: any theme (including edited ones) can be exported as `.embertheme` with fresh hashes.

## Package (`.embertheme`)

Zip with `ember-theme.json` and up to 31 asset files. Allowed: `json md txt png jpg jpeg ttf otf`.
Limits: 12 MB package, 6 MB per file, 16 MB uncompressed. Same path rules and integrity checks as
plugins (see [plugins/sideloading.md](../plugins/sideloading.md)). Images are decoded with a
8-megapixel cap.

## Built-in themes

Ember Dark (default), Ember Light, Cyberpunk, Midnight, Minimal, RGB Neon — in `/themes`, also the
reference examples for theme authors.
