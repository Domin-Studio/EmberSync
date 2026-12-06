# Installing plugins manually (sideloading)

Users can install a `.emberplugin` file without the Marketplace: *Marketplace → Import plugin…*.
Sideloading goes through exactly the same checks as a Marketplace install; the only difference is
that there's no catalogue checksum, so the install dialog marks the plugin **Unverified**.

## Package format (`.emberplugin`)

A zip archive:

```
ember-plugin.json      manifest (files map lists every other file's SHA-256)
plugin.wasm            the module named by "entry"
CHANGELOG.md           optional
README.md, preview.png optional
```

## Checks, in order

1. **Size**: package ≤ 20 MB, ≤ 128 entries, each file ≤ 32 MB, total uncompressed ≤ 48 MB —
   measured on the bytes actually decompressed, so zip bombs are cut off.
2. **Paths**: no absolute paths, `..`, backslashes, drive letters, reserved Windows names
   (`CON`, `NUL`, …), trailing dots/spaces, symlinks, or case-insensitive duplicates.
3. **File types**: only `json`, `wasm`, `md`, `txt`, `png`, `jpg`, `jpeg`, `webp`. Executables,
   DLLs and scripts are rejected.
4. **Manifest**: schema, ID format, semver, minimum EmberSync version, platform, type, known
   permissions, dependencies, https URLs, effect/parameter definitions.
5. **Integrity**: every file's SHA-256 matches the manifest; no unlisted files; no missing files.
6. **WebAssembly**: parsed and validated by wasmi; only `ember.*` imports; required exports present.
   Nothing is executed.
7. **Install plan**: fresh install, update, reinstall, or downgrade (warned).
8. **Dependencies**: required plugins installed with matching versions, or the install is refused.
9. **Permissions**: reviewed by the user.

Then files are written to a staging folder, re-verified from disk, and swapped in atomically. If
anything fails, the previous version stays in place.

## Developer mode

*Marketplace → Developer → Developer mode* also loads unpacked folders from
`%APPDATA%\EmberSync\plugins\dev\<id>\` (use *Add plugin folder…* or `ember-dev install-dev`). They
get the same sandbox, permission checks and validation; only the zip step is skipped.

## Removing

*Installed → Uninstall* deletes `plugins\<id>\`. Uninstall is refused while another installed
plugin depends on it. Private data in `plugins\data\<id>\` is kept.
