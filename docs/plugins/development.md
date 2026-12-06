# Plugin development

The step-by-step guide (setup, project template, manifest, permissions, testing, packaging,
publishing and submitting) lives in the marketplace repository:
**[EmberSync-Marketplace/plugins/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/plugins/README.md)**.

Reference material in this repository:

- [sdk.md](sdk.md) — SDK types and host API
- [permissions.md](permissions.md) — what each permission allows
- [architecture.md](architecture.md) — sandbox, lifecycle, ABI
- [sideloading.md](sideloading.md) — package format and install checks
- All plugins live in the [EmberSync-Marketplace](https://github.com/Domin-Studio/EmberSync-Marketplace/tree/main) repository: [examples](https://github.com/Domin-Studio/EmberSync-Marketplace/tree/main/plugins/examples)
  (Aurora, CPU Heat, Audio Bars) and the [14 official plugins](https://github.com/Domin-Studio/EmberSync-Marketplace/tree/main/plugins/official). This app
  repository only contains the SDK, the sandbox host and the code that downloads plugins.
- The starter that `ember-dev new` writes is in [`crates/embersync-devtool/template/`](../../crates/embersync-devtool/template)

## Developing against a local EmberSync checkout

```powershell
$env:EMBERSYNC_SDK_PATH = "D:\EmberSync\crates\embersync-plugin-sdk"   # ember-dev new uses a path dependency
cargo build --release -p embersync-devtool
target\release\ember-dev.exe new my-fx
```

The examples build together: `cd plugins; cargo build --release` (targets wasm32 via
`plugins/.cargo/config.toml`).

## Version compatibility

- `min_embersync` in the manifest is checked at install and load time.
- The ABI version (`ember_abi_version`, currently 1) only changes with a major EmberSync release;
  plugins built for ABI 1 keep loading as long as EmberSync supports it.
- New host functions are added without breaking existing plugins (an unused import is never
  required).
