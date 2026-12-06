# Plugin SDK reference (`embersync-plugin-sdk`)

Dependency-free Rust crate for writing effect plugins. Compile with
`--target wasm32-unknown-unknown`. On the host it also compiles (host calls return "denied"), so
you can unit-test effects with `cargo test`.

```toml
[dependencies]
embersync-plugin-sdk = { git = "https://github.com/Domin-Studio/EmberSync" }
```

## Types

| Item | Description |
|---|---|
| `Rgb { r, g, b }` | 3-byte colour. `new`, `from_u32(0xRRGGBB)`, `scale(f)`, `lerp(other, t)`, `hsv(h, s, v)`, `BLACK`, `WHITE` |
| `Frame { t, dt, positions }` | seconds since start, seconds since last frame, `&[[f32; 2]]` canvas positions (0–1, y down) |
| `Params` | `float(i)`, `bool(i)`, `color(i)`, `choice(i) -> usize`, `palette(i) -> Vec<Rgb>`; `i` = parameter index in the manifest |
| `trait Effect` | `fn new(&Params) -> Self`, `fn render(&mut self, &Frame, &mut [Rgb])`, `fn animated(&self) -> bool { true }` |
| `sample_palette(&[Rgb], t)` | smooth, wrapping palette lookup |
| `ember_plugin!(A, B, …)` | generates the ABI exports; order = `effects` order in the manifest |

## Host API (`host`)

| Function | Permission | Returns |
|---|---|---|
| `log(Level, &str)` | none | — (rate-limited) |
| `audio_level()` | `audio.read` | `Option<f32>` 0–1 |
| `audio_bands()` | `audio.read` | `Option<[f32; 16]>` low → high |
| `sensor(Sensor::CpuLoad / MemoryLoad / Temperature)` | `sensors.read` | `Option<f32>` |
| `screen_sample(x, y)` | `screen.read` | `Option<Rgb>` |
| `storage_get(key)` | `storage` | `Option<String>` |
| `storage_set(key, value)` | `storage` | `Result<(), i32>` (`-4` = over 64 KiB quota) |

## Performance tips

- Do work proportional to `positions.len()`; avoid allocating inside `render`.
- Return `false` from `animated()` for effects that don't change over time.
- Typical cost: ~0.35 µs per LED per frame in the interpreter; budget is about 8 M instructions
  per call.

## Tooling

`ember-dev new | build | pack | validate | install-dev` — see the
[marketplace guide](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/plugins/README.md).
