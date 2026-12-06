# Submitting to the Marketplace

Every plugin and theme is a folder in
**[Domin-Studio/EmberSync-Marketplace](https://github.com/Domin-Studio/EmberSync-Marketplace)**.
Step-by-step guides:

- Plugins: [plugins/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/plugins/README.md)
- Themes: [themes/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/themes/README.md)

## Summary

1. Fork the marketplace repository and add your folder: `plugins/<name>/` (Rust source +
   `ember-plugin.json`) or `themes/<name>/` (`ember-theme.json` + optional font/images).
2. Open a pull request. CI checks the folder (SDK-only dependencies, no build scripts, allowed file
   types, unique id), runs the tests, builds the plugin to WebAssembly, packs and validates it.
3. A maintainer reviews: the code is honest, permissions are justified, and the work is yours to
   publish.
4. After the merge, CI publishes the package and regenerates the index in the `packages` release.
   It appears in EmberSync's Marketplace without anyone editing a listing.

## Listing statuses

| Status | Meaning |
|---|---|
| `verified` | Made by Domin Studio (`studio.domin.*` ids) |
| `community` | Third party, reviewed before merging — **not a security audit** |

## Removal

Items are removed for broken packages, misleading descriptions, unneeded permissions, copied
work, or anything that attempts to bypass EmberSync's sandbox or safety checks. Report an item
from inside EmberSync (*Report this listing*) or by
[opening an issue](https://github.com/Domin-Studio/EmberSync-Marketplace/issues/new?labels=report).
