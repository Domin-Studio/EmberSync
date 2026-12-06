# Roadmap

Honest status per phase. "Done" means implemented **and** tested (unit/integration tests, and
hardware where stated).

## Phase status

| Phase | Status |
|---|---|
| 1 Research | Done for SignalRGB, OpenRGB & protocol projects, manufacturer apps (overview depth for brands without test hardware) |
| 2 Architecture | Done — see [architecture.md](architecture.md) |
| 3 Core application | Done: service, discovery, device management, profiles, config, IPC. UI in progress |
| 4 RGB functionality | Done: effect engine (14 effects), sync canvas, per-device/zone overrides, layout model. Custom effects via WASM plugins done; layout editor UI in progress |
| 5 Advanced | Audio + screen + sensor inputs implemented (not yet benchmarked). Game integrations: not started. Additional hardware: ongoing |
| 6 Optimisation | Service measured and optimised (see [performance.md](performance.md)); long-run tests pending |
| 7 Release prep | Not started (installer, signing, release builds need approval) |

## Device-by-device roadmap

Chosen by **protocol availability × ability to test physically**, not brand popularity.

| Priority | Device / family | Protocol source | Test hardware | Status |
|---|---|---|---|---|
| 1 | ASUS Aura USB mainboards | OpenRGB | Yes (B550-F) | Verified |
| 1 | Razer extended-matrix keyboards | openrazer/OpenRGB | Yes (Cynosa Lite) | Verified (lighting, brightness) |
| 1 | SteelSeries Aerox 5 | rivalcfg | Yes | Verified (lighting, DPI, battery) |
| 1 | SteelSeries Arctis Pro Wireless | HeadsetControl | Yes | Verified (status, battery) |
| 2 | HyperX QuadCast S lighting | OpenRGB | Yes | Next |
| 2 | Aerox 5 button remap, 2.4 GHz mode | rivalcfg | Partly (no dongle) | Planned |
| 2 | Razer mice (DPI, polling, lighting) | openrazer | No | Experimental drivers only after review |
| 3 | Logitech HID++ 2.0 (DPI, report rate, onboard profiles, lighting) | Solaar/libratbag research | No | Planned — needs hardware |
| 3 | Corsair peripherals | OpenRGB/ckb-next | No | Planned |
| 3 | MSI Mystic Light USB, Gigabyte RGB Fusion 2 USB, ASRock Polychrome USB | OpenRGB | No | Planned (experimental) |
| 3 | OpenRGB SDK bridge (access OpenRGB's devices incl. RAM via its driver) | OpenRGB SDK doc | Needs OpenRGB | Planned |
| — | SMBus RAM / GPU I²C natively | — | — | Not planned without a safe, signed driver story |

## Feature roadmap

- UI: Home, Devices (adaptive device pages), Effects, Layout editor, Profiles, Integrations,
  Marketplace (Plugins/Themes/Installed/Updates/Developer), Settings. **In progress.**
- Plugin device integrations: host-mediated HID for allow-listed VID/PID declared in the manifest
  (ABI reserved, not enabled).
- Game integrations: CS2 Game State Integration (official, local HTTP), others where an official API exists.
- Software macros with a game-safe policy (see manufacturer analysis).
- Installer (per-user, no admin), start with Windows, release builds — **require owner approval to publish**.
