# EmberSync architecture

## Process model

```
┌──────────────────────────────┐   named pipe (per user, local only)   ┌──────────────────────┐
│ embersync-service.exe (tray) │ ◄──────── length-prefixed JSON ──────► │ embersync.exe (UI)   │
│  • owns all hardware         │                                         │  • egui window       │
│  • RGB engine + scheduler    │                                         │  • marketplace (net) │
│  • plugin host (WASM)        │                                         │  • theme engine      │
│  • no network                │                                         │  • closable any time │
└──────────────────────────────┘                                         └──────────────────────┘
```

**Why two processes?** The lighting must run 24/7, the window rarely. A GPU-rendered window pulls
in graphics drivers and fonts (tens of MB) — keeping that out of the always-on process is what
lets the service sit at ~14 MB working set / ~2–3 MB private memory. Closing the UI frees all of
its memory; lighting is unaffected. It also means the network-using code (marketplace) is never
loaded in the process that has hardware access.

## Crates

| Crate | Responsibility | Depends on |
|---|---|---|
| `embersync-core` | Data model: colours, devices/zones, typed peripheral settings, effects, layout, profiles, config persistence, IPC protocol, brand icon | serde |
| `embersync-hw` | Driver trait, allow-list registry, HID discovery, device drivers, transports (HID + mock) | core, hidapi (`windows-native`, pure Rust) |
| `embersync-engine` | Effect trait + built-ins, input providers (audio/screen/sensors), per-device I/O workers, scheduler/device manager | core, hw, windows |
| `embersync-plugin` | Plugin manifest/permissions/package validation, install/update/rollback, WASM host | core, engine (runtime feature), wasmi, zip |
| `embersync-theme` | Theme schema, validation, packages, built-ins | core, plugin (package code only) |
| `embersync-market` | GitHub marketplace client (generated index), cache, verified downloads | core, ureq (rustls) |
| `embersync-service` | Tray, IPC server, OS event hooks, engine thread | core, engine, plugin |
| `embersync-ctl` | CLI client | core |
| `embersync` (UI, in progress) | Desktop UI | core, plugin (no runtime), theme, market, egui |

Hardware code never depends on UI code; the UI never touches hardware.

## Threads in the service

| Thread | Wakes when |
|---|---|
| main | tray clicks, `WM_DEVICECHANGE`, session lock, foreground-window change (all OS events) |
| engine | a request arrives, an animated frame is due, a keep-alive is due, a battery refresh is due (every 5 min, only for battery devices) |
| `dev-*` (one per device) | a new frame or command for that device |
| ipc-accept / ipc-client | a UI connects / sends a request |
| input-audio / -screen / -sensors | exist **only** while an active effect needs them |

With a static colour and no keep-alive devices, the engine thread blocks indefinitely: measured
0 ms CPU in 30 s.

## The engine

1. **Canvas**: every device has a `Placement` (normalised rectangle + rotation). Each LED gets a
   canvas position from its zone shape (single, linear, matrix, custom). Positions are computed
   once per layout change into one flat array.
2. **Layers**: a base effect over all LEDs, plus optional per-device/per-zone overrides. Effects
   implement `render(ctx, out)` over a slice of positions → colours; no per-frame allocation.
3. **Scheduling**: render only if something changed (`needs_render`) or an effect is animated and
   a frame is due (target fps with an 8 ms wake-up slack to defeat Windows' 15.6 ms timer
   rounding, without raising system timer resolution).
4. **Dedup**: a device receives a frame only if its colours differ from what it last got, or its
   driver declares a keep-alive (e.g. WLED).
5. **I/O isolation**: frames are handed to per-device workers through a one-slot "latest wins"
   mailbox. A device slower than the frame rate drops intermediate frames; it never delays the
   engine or other devices. Workers pause a device for 10 s after 5 consecutive errors and report
   disconnects; the engine removes gone devices and re-scans on the next USB arrival event.
6. **Panics**: an effect that panics is caught and its layer blanked; plugins are additionally
   sandboxed (below).

## Devices and settings

`DeviceInfo` carries zones (LED geometry), capability flags and a list of `SettingDescriptor`s
(typed: toggle, range, choice, DPI stages, colour, status, action). The UI renders device pages
from descriptors, so a mouse shows DPI/polling and a headset shows sidetone — and a setting the
hardware lacks is simply absent. Every value is validated against its descriptor **before** any
bytes are built. Common concepts use shared keys (`dpi_stages`, `polling_rate`…) so a profile can
set "FPS = 800 DPI" across brands, while vendor-specific settings use their own keys.

Profiles store only settings the user explicitly changed; EmberSync never "resets" a device
setting the user did not touch.

## Plugins (summary)

WebAssembly modules run in **wasmi** (interpreter, no JIT): only 7 `ember.*` host functions are
linkable (no WASI, files, network or processes), each permission-checked; per-instance 32 MiB
memory cap; fuel budget per call stops infinite loops; repeated faults disable the plugin. See
[plugins/architecture.md](plugins/architecture.md).

## Persistence and recovery

- Config: `%APPDATA%\EmberSync\service.json` — atomic write (temp → fsync → rename), previous
  version kept as `.bak`, corrupt files quarantined as `.corrupt-N`, then validated/repaired
  (e.g. duplicate profile IDs, out-of-range values). Writes are debounced (800 ms).
- Logs: `%LOCALAPPDATA%\EmberSync\logs\service.log`, rotated at 2 MB.
- Plugins/themes: atomic staged installs with rollback; plugin data survives updates.
- `EMBERSYNC_HOME` overrides all paths (portable mode, tests).

## Security boundaries

| Boundary | Enforcement |
|---|---|
| Unknown USB devices | Never opened (allow-list on VID/PID + interface/usage page) |
| Dangerous device commands | Not implemented (e.g. Aura flash commit); per-frame Razer writes use NOSTORE |
| Kernel access | None. No drivers installed, no SMBus/PCI/MSR access |
| IPC | Per-user pipe name, default DACL (only the user, SYSTEM, admins can write), remote clients rejected, 8 MiB frame cap |
| Network | Service: none (except user-added WLED on LAN). UI: GitHub allow-list only, on user action |
| Plugins | WASM sandbox + permission checks + resource limits |
| Themes | Data only; contrast validation; 15 s confirm-or-revert; reset via tray / `--reset-theme` |

## Key decisions

| Decision | Alternatives considered | Why |
|---|---|---|
| Rust everywhere | — | Requirement; also memory safety for long-running device code |
| egui (immediate mode) for the UI | Slint, Iced | Repaints only on input/animation (`request_repaint` on demand), small dependency tree, already used across Domin Studio apps (Ember Player, EmberGrab) so components and expertise are shared |
| Separate service + UI processes | single process, hide window | Measurable memory win; isolation of network and hardware code |
| hidapi `windows-native` | C hidapi | No C toolchain dependency, pure Rust |
| wasmi for plugins | Wasmtime, native DLLs, Lua | Small, pure Rust, fuel metering, no JIT attack surface; adequate speed for per-LED maths |
| JSON IPC over named pipe | gRPC, shared memory | Simple, debuggable (`embersync-ctl`), request/response only when UI is visible |

## Elevated components (RAM lighting and motherboard sensors)

Everything above runs as the normal user. The **only** component that ever runs with
administrator rights is `embersync-smbus.exe`, and only after the user presses *Enable RAM
lighting* and approves the Windows UAC prompt.

| | |
|---|---|
| Why elevated | RAM lighting sits on the motherboard SMBus, reachable only through a kernel driver. EmberSync uses the signed, maintained **PawnIO** driver (installed by the user from pawnio.eu) instead of shipping its own driver. |
| Module | `SmbusPIIX4.bin` from PawnIO's official GitHub release, downloaded by the UI and checked against a pinned SHA-256; PawnIO also verifies module signatures in the kernel. |
| What it does | Identifies Crucial Ballistix controllers with **reads only** (registers 0xA0–0xAF must read 0x00–0x0F), confirms the "Micron" string, then accepts colour frames for those addresses only. |
| What it refuses | Any write to SPD/temperature addresses (0x18–0x1F, 0x30–0x37, 0x50–0x57) or to any address it did not identify — enforced in `GuardedSmbus` regardless of caller. No raw SMBus requests exist in its protocol. |
| Interface | Named pipe `…\EmberSync.<user>.SMBus` (local only); requests: `List`, `SetColors { addr, colors }`. |
| Coordination | Holds the system-wide `Global\Access_SMBUS.HTP.Method` mutex per transfer, like other hardware tools. |
| Lifetime | Exits by itself within ~20 s after the EmberSync service stops. |
| Sensors | Loads PawnIO's `LpcIO.bin` (same pinned release) and reads the Nuvoton NCT6798D fan tachometers and temperatures. `superio::Guarded` lets through only config enter/exit (0x87/0xAA), the logical-device select (register 0x07) and the monitor's index and bank-select registers. No clearing of BIOS locks. **Fan control** (owner-approved): writes to a fan's mode (0x102…) and duty (0x109…) registers only after saving its BIOS bytes, duty never below 40 % (CPU fan) / 30 %; the helper runs a 1 s loop (curve from CPU temperature, 3 %/s ramp-down, 100 % at 85 °C) and restores the saved bytes on BIOS mode, a 15 s lease timeout (`SetFans` not refreshed), exit, or panic. Holds `Global\Access_ISABUS.HTP.Method` per read (shared with LibreHardwareMonitor, FanControl and others). Requests: `Sensors`, `SetFans`. |
| Connections | Up to 4 local clients (RAM lighting and sensor polling use separate connections). The first pipe instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so no other process can create the name first. |
