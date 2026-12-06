# Performance

All numbers measured, not estimated. Machine: Windows 11 Pro (build 26300), 16 logical CPUs,
release build (`lto = "thin"`, `codegen-units = 1`). "Private" = private bytes (commit),
"WS" = working set, both from `GetProcessMemoryInfo`.

## Targets vs results (service process)

| Resource | Target | Result | Conditions |
|---|---|---|---|
| Idle RAM | < 50 MB | **13.9 MB WS / 2.3 MB private** | 4 real devices, static colour |
| Background RAM | < 100 MB | **13.8 MB WS / 2.4 MB private** | 4 real devices, rainbow wave 30 fps |
| Idle CPU | ≈ 0 | **0 ms CPU in 30 s** | static colour |
| Animated CPU | — | **0.78 % of one core** (0.05 % of machine) | rainbow wave, 30 fps, Aura + Razer + Aerox 5 + Arctis |
| Render cost | — | **10–16 µs per frame** | 4 real devices (71 LEDs) or 4 simulated (214 LEDs) |
| Frame rate | 30 fps target | **29.6–31.0 fps** | real devices, after per-device I/O workers |
| Threads | minimal | 7 static, 8 animated | main, engine, ipc, 4 device workers (+1 transient) |

Baseline on the same PC, same hour: `SignalRgb.exe` **272 MB WS / 1,176 MB private**, 964 CPU
seconds since boot (not a controlled benchmark of SignalRGB — just what it was using).

The UI process is not included above (it is closed when not in use); its numbers will be added
when the UI lands.

## Elevated helper (RAM lighting + motherboard sensors)

Measured 2026-12-06 with 9 real devices including 4 Crucial Ballistix sticks; CPU time from
`Get-Process` over 30 s, UI closed.

| Case | Service | Helper (`embersync-smbus`) |
|---|---|---|
| Static colour, sensors not polled | **0.000 s** | **0.000 s** |
| Animated wave, RAM at 30 fps (before the fix) | 0.9 s (3 %) | **19.5 s (65 % of one core)** |
| Animated wave, RAM capped at 10 fps + unchanged planes skipped | 0.19 s (0.6 %) | **5.1 s (17 % of one core)** |

Why: every RAM frame is 6 SMBus transactions per stick (~7 ms on the 100 kHz bus), and PawnIO's
SMBus module busy-waits for each one, so CPU time follows bus time. Earlier measurements covered
only the service process and missed this. Next step: a user-selectable RAM refresh
(smooth / eco / static), see the roadmap.

Sensor polling (fans + temperatures, ~70 register reads every 2 s) runs only while the UI is open
or a temperature effect is active; with the UI closed the helper is idle (first row).

## Findings that changed the design

1. **Serialized device I/O capped the frame rate.** Measured per-device `set_colors` latency:
   Aerox 5 **17.4 ms**, Aura **2.7 ms**, Razer **1.7 ms**. In one thread that summed to 22–92 ms per
   frame (7–20 fps). Moving each device to its own worker with a latest-frame mailbox restored
   30 fps with an engine frame time of ~15 µs.
2. **Windows timer granularity.** Sleeping exactly one frame interval produced ~23 fps (sleeps
   round up to 15.6 ms ticks). An 8 ms slack on wake-ups fixed it (27.5–29.7 fps) without calling
   `timeBeginPeriod`, which would raise power use system-wide.

## How to reproduce

```powershell
cargo build --release -p embersync-service -p embersync-ctl
$env:EMBERSYNC_HOME = "D:\tmp\es-bench"          # isolated config
target\release\embersync-service.exe --no-ui      # add --no-hardware for simulated devices only
target\release\embersync-ctl.exe demo on          # with --no-hardware
target\release\embersync-ctl.exe effect builtin:rainbow_wave
target\release\embersync-ctl.exe stats 10         # WS, private, fps, frame time, writes/s
target\release\embersync-ctl.exe diag             # per-device write latency
```

CPU over a window (PowerShell):

```powershell
$p = Get-Process embersync-service; $c0 = $p.TotalProcessorTime; Start-Sleep 30; $p.Refresh()
($p.TotalProcessorTime - $c0).TotalMilliseconds
```

## Still to measure

- Long-running stability (24 h+ memory trend) — scripted with `embersync-ctl stats 86400`.
- Audio spectrum and screen ambience CPU (providers implemented; not yet benchmarked).

## Later measurements (2026-12-06, same machine)

| Scenario | Result |
|---|---|
| Static colour, 5 devices incl. HyperX QuadCast S (needs a 1 s keep-alive) | **16 ms CPU in 30 s = 0.05 % of one core**; 17.3 MB WS / 3.3 MB private |
| Same with a 100 ms keep-alive (OpenRGB's interval) | 594 ms CPU in 30 s = 2 % of one core — why EmberSync uses 1 s |
| Aurora WASM plugin driving 4 real devices | 31 fps, 63 µs per frame; service 16.4 MB WS / 5.0 MB private with 2 plugins loaded |
| Plugin render cost, 300 LEDs | built-in rainbow 4.4 µs/frame; one WASM effect ≈105–112 µs/frame; scales linearly (10 instances ≈1.1 ms) |
| Plugin load (validate + compile) | 0.9 ms; instantiate 0.4–1.5 ms |
| Plugin package sizes | Aurora 13.9 KB, CPU Heat 9.5 KB, Audio Bars 10.8 KB |

### UI process (only while the window is open)

| Renderer | Working set | Private |
|---|---|---|
| OpenGL (glow, shipped) | ~100–107 MB | ~170–200 MB |
| wgpu / Direct3D 12 (tested, rejected) | 172 MB | 463 MB |

Most of the UI's memory is the GPU driver (`atio6axx.dll`, AMD's OpenGL driver, alone maps 80 MB).
Closing the window frees all of it; lighting keeps running in the service. A lighter renderer
(Direct3D 11 or software) is on the roadmap.
