<p align="center"><img src="assets/icon/embersync-128.png" width="112" alt="EmberSync"></p>

# EmberSync

**One lightweight, free app for your PC's RGB lighting and peripherals.** Written in Rust by Domin Studio.

EmberSync controls RGB hardware from different manufacturers through one engine, synchronises
effects across all of them, and is growing into a replacement for per-vendor peripheral software
(DPI, polling rate, headset settings…). No account, no subscription, no telemetry, no ads.

> **Status: early development (v0.1).** Engine, service, desktop UI, plugin system, theme engine
> and marketplace work and are tested (115 automated tests + hardware verification). Many device
> families are still to come. See [What works today](#what-works-today) — nothing is claimed that was not tested.

## Why

| | SignalRGB (measured on the developer's PC, Dec 2026) | EmberSync service (same PC) |
|---|---|---|
| Memory | 272 MB working set / 1,176 MB private | **13.8 MB / 2.4 MB** |
| CPU, static colour | — | **0 ms in 30 s** |
| CPU, animated, 4 devices @ 30 fps | — | **0.78 % of one core** |
| Price | Free tier; audio visualisers, game integrations, fan control in Pro | Free, everything |

Numbers and methodology: [docs/performance.md](docs/performance.md).

## What works today

| Area | State |
|---|---|
| RGB engine | 14 built-in effects (static, gradient, rainbow, waves, comet, twinkle, fire, audio spectrum/pulse, screen ambience, temperature/load), canvas-synchronised across devices, per-device/zone overrides, brightness, profiles |
| Scheduling | Static colours render once then sleep; frame dedup; per-device I/O workers; ~30 fps on real hardware |
| Devices — **verified on real hardware** | ASUS Aura USB mainboard (onboard + ARGB header), Razer Cynosa Lite (lighting, hardware brightness), SteelSeries Aerox 5 Wireless (lighting, DPI stages, battery), SteelSeries Arctis Pro Wireless (connection + battery), HyperX QuadCast S (lighting) |
| Devices — experimental | Other Aura USB mainboard PIDs, Aerox 5 variants/dongle, WLED/DDP network strips — implemented from protocol research, **not** physically tested |
| Plugins | Sandboxed WebAssembly effects (wasmi): permissions, fuel/memory limits, crash isolation, `.emberplugin` packages, atomic install/update/rollback |
| Themes | Declarative JSON themes with contrast validation, 6 examples |
| Marketplace | Plugins and themes as folders in a GitHub repo; merged pull requests appear in the app. ETag caching, rate-limit handling, checksum-verified downloads |
| UI | Native-looking desktop app: live effect gallery, dashboard, adaptive device pages, drag-to-arrange layout, profiles, marketplace, theme editor |
| Marketplace | [Domin-Studio/EmberSync-Marketplace](https://github.com/Domin-Studio/EmberSync-Marketplace) — how to make and submit plugins and themes |

Full device list: [docs/hardware/compatibility.md](docs/hardware/compatibility.md).

## Architecture in one paragraph

A tiny background **service** (`embersync-service.exe`, tray icon) owns the hardware and runs the
engine; the **UI** (`embersync.exe`) is a separate process that talks to it over a local named pipe
and can be closed completely without stopping your lighting. Details:
[docs/architecture.md](docs/architecture.md).

## Building

Requires Rust stable (see `rust-toolchain.toml`) on Windows 10/11 x64.

```powershell
cargo build --release
cargo test --workspace
```

`embersync-ctl` controls a running service from the command line (`embersync-ctl devices`,
`embersync-ctl effect builtin:rainbow_wave`, `embersync-ctl stats 10`).

## Privacy

The service never opens a network connection except to network lighting devices you add
yourself (WLED). The UI contacts GitHub only when you open the marketplace or check for updates.
No telemetry, no accounts. See [docs/privacy.md](docs/privacy.md).

## Licence

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Device protocol knowledge was learned from public research by OpenRGB, openrazer, rivalcfg and
HeadsetControl; no code was copied from those projects. See [docs/research/competitor-analysis.md](docs/research/competitor-analysis.md).
