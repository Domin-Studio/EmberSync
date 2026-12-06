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
| `Rgb::saturating_add(other)` | additive blend for overlapping lights (meteors, rings, bursts) |

## Helpers (`util`)

Deterministic and allocation-free, so the same time always gives the same picture.

| Function | Use |
|---|---|
| `hash(u32)`, `rand01(u32)` | stateless randomness: derive "random" positions from an index or time slot |
| `noise2(x, y)`, `fbm(x, y, octaves)` | smooth value noise / layered noise in 0–1 (clouds, water, flames) |
| `smoothstep(e0, e1, x)`, `fract(x)` | easing and wrapping |
| `Rng::new(seed)`, `next_f32()`, `range(lo, hi)` | small seeded generator when you do keep state |

## Testing (`testing`)

Unit-test effects natively with `cargo test --target x86_64-pc-windows-msvc` — no EmberSync needed.

```rust
use embersync_plugin_sdk::testing::*;
let p = ParamsBuilder::default().color(0xff0000).float(1.0).build(); // manifest order
assert_lively::<MyEffect>(&p);              // lights something, and changes if animated
let frames = render_frames::<MyEffect>(&p, &grid(24, 6), 60);    // inspect pixels yourself
```

Host functions return `None` natively, which also tests your "permission not granted" path.
The [official plugins](https://github.com/Domin-Studio/EmberSync-Marketplace/tree/main/plugins/official) in the EmberSync-Marketplace repository are complete examples.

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
