# SignalRGB analysis

Research for EmberSync, December 2026. Claims about SignalRGB are sourced below; measurements
marked *(measured)* were taken on the EmberSync developer's PC (Windows 11, Ryzen + RX 9070,
ROG STRIX B550-F) with SignalRGB 2.5.86 installed and running. User feedback is quoted from
public posts; individual posts are anecdotes, so this document only calls something a *recurring*
complaint when several independent sources report it.

## 1. Feature overview and comparison

| Feature | SignalRGB | EmberSync (Dec 2026) |
|---|---|---|
| Price model | Free tier + **Pro subscription** (reported $3–5/month); paid "Light Points" for individual premium effects | Free, no tiers |
| Device support | Large catalogue; device plugins are open-source JavaScript files run by SignalRGB | Allow-listed Rust drivers (4 device families verified, more experimental); sandboxed WASM plugins planned for devices |
| Effects | 100+ free effects; "Lightscripts" are HTML/JS pages rendered in an embedded browser (Qt WebEngine) | 14 native Rust effects; WASM effect plugins (interpreted, sandboxed) |
| Canvas / layouts | Devices placed on a 2-D canvas; effects sample it | Same idea: devices placed on a normalised canvas; effects are functions of LED position |
| Screen ambience | Basic free; "advanced pixel-accurate" in Pro | Free; DXGI capture with GPU downsampling |
| Audio visualiser | **Pro only** | Free (WASAPI loopback + FFT) |
| Game integrations | **Pro only** | Not implemented yet (see roadmap) |
| Fan/cooling control, monitoring | **Pro** | Not implemented |
| LCD screens | Limited free, full in Pro | Not implemented |
| Profiles | Yes | Yes, incl. per-device settings and auto-switch by foreground app |
| Account | Account system exists; Pro tied to account | No account |
| Peripheral settings (DPI etc.) | Mouse CPI management on free tier; limited elsewhere | DPI stages, polling rate, timers, battery, headset sidetone/auto-off for supported devices |

Sources: [SignalRGB Free vs Pro](https://docs.signalrgb.com/gettingstarted/free-vs--pro),
[Pro features](https://docs.signalrgb.com/guides/account-billing/about-pro-features/),
[Light Points](https://signalrgb.com/lightpoints),
[Tom's Hardware hands-on](https://www.tomshardware.com/features/whirlwindfx-signalrgb-hands-on),
[Lightscripts are webpages](https://docs.signalrgb.com/lightscripts/it-s-a-webpage),
[Device plugin docs](https://docs.signalrgb.com/developer/plugins/).

## 2. Recurring complaints

| Complaint | Evidence | What EmberSync does about it |
|---|---|---|
| **Memory growth / high RAM** | Official docs have a "Memory Usage Issues" page describing RAM that climbs over hours/days; forum threads report 1.5 GB–2.8 GB and one 15 GB case. *(measured)* 272 MB working set and **1,176 MB private bytes** for `SignalRgb.exe` on our test PC. | Service is ~14 MB working set / ~2.4 MB private with 4 devices animating; long-running leak test in `docs/performance.md`. UI is a separate process that can be closed. |
| **CPU use from the embedded browser** | Several forum threads name `QtWebEngineProcess.exe` at 10–25% CPU, one at 47% in-game; docs suggest switching D3D12→D3D11. *(measured)* 964 CPU-seconds accumulated by `SignalRgb.exe` since boot. | No browser engine. Effects are native code or interpreted WASM with a fuel budget; static lighting uses 0 CPU. |
| **Paywall on features users expect** | Audio visualisers, game integrations, fan control and advanced screen ambience are Pro; reviewers list the paywall as the main con. | Everything free; no feature gating in code. |
| **Conflicts with vendor software** | Official "Conflicting Programs" and device-detection guides tell users to disable iCUE, Synapse, Aura etc.; one report of Synapse 4 refusing to start while SignalRGB ran. | Same physical limitation (two apps cannot drive one controller). EmberSync shows which devices are open, never hides the problem, and aims to replace the vendor apps' *settings* too so they can be uninstalled. |
| **Devices not detected / need admin** | Docs: devices that answer slowly during the startup scan get skipped; forum: RAM missing without admin. | Event-driven re-scan on every USB arrival (`WM_DEVICECHANGE`) with retry back-off, plus a manual "Rescan". No admin needed for USB HID devices. SMBus RAM is out of scope until a safe driver story exists (see competitor analysis). |
| **Updates breaking things** | Forum threads: crash loops after sign-in, crash on launch after update, "Windows service not running" after update; changelog adds a plugin rollback feature. | Plugin/theme installs are atomic with rollback; config writes are atomic with backups and corruption quarantine; no forced auto-update. |
| **Overwhelming setup** | Reviews list initial setup as a drawback. | First run starts the tray service and opens the UI; devices appear automatically; layout defaults are generated. |

Sources: [Memory usage issues (official)](https://docs.signalrgb.com/troubleshooting/common-issues/memory-leaks/),
[Forum: taking up a ton of RAM](https://forum.signalrgb.com/t/signal-rgb-taking-up-a-ton-of-ram/4356),
[Forum: still a big memory leak](https://forum.signalrgb.com/t/signal-still-has-a-big-memory-leak-issue/8990),
[Forum: High CPU QtWebEngine](https://forum.signalrgb.com/t/high-cpu-usage-from-qtwebengine-signal/3132),
[Forum: insane CPU in-game](https://forum.signalrgb.com/t/insane-cpu-usage-while-in-game/3029),
[Device detection guide](https://docs.signalrgb.com/guides/device-configuration/about-device-detection/),
[Conflicting programs](https://docs.signalrgb.com/troubleshooting/software-conflicts/conflicting-programs/),
[Forum: crash on startup since update](https://forum.signalrgb.com/t/crash-on-startup-since-the-new-update/4281),
[Forum: fails to start after login](https://forum.signalrgb.com/t/signalrgb-fails-to-startup-after-login/9826),
[Service issues](https://docs.signalrgb.com/troubleshooting/software-conflicts/signalrgb-services/),
[Trustpilot reviews](https://uk.trustpilot.com/review/signalrgb.com).

## 3. What users like (keep these)

- **One app for many brands** and a large device catalogue — the core value proposition.
- **The canvas/layout model**: effects flowing across physically arranged devices.
- **Lots of free effects** and an active community making more.
- **Screen sync** and audio-reactive lighting (when paid for).
- Open-source device plugins that the community can extend.

EmberSync keeps the canvas model, keeps everything free, and keeps extensibility — but runs
community code in a WASM sandbox rather than as unrestricted JavaScript.

## 4. Hardware compatibility findings

- SignalRGB supports devices through per-device JavaScript plugins that speak HID/USB, plus its own
  SMBus driver for RAM/motherboards (it moved off the vulnerable WinRing0 driver; see
  competitor analysis).
- Support quality varies per plugin; the plugin repository includes community plugins with
  "use at your own risk" disclaimers (e.g. [Delido/signalrgb-plugins](https://github.com/Delido/signalrgb-plugins)).
- *(observed)* On the test PC, SignalRGB and Armoury Crate services were both running; this is
  the exact conflict situation the docs warn about.

## 5. Technical challenges for EmberSync

1. **Breadth of hardware** is the moat. It took SignalRGB/OpenRGB years; EmberSync must grow it
   device by device with honest verification states, and lean on a plugin ecosystem and an
   optional OpenRGB bridge.
2. **SMBus devices** (most RGB RAM, many motherboards' I²C controllers) need ring-0 access. Safe
   options are limited (see competitor analysis). EmberSync does not install a kernel driver.
3. **Exclusive access**: vendor software must be closed for EmberSync to own a controller.
4. **Effect authoring**: HTML/JS effects are easy to write but expensive to run. EmberSync's
   answer is native effects + WASM plugins (any language that targets wasm32) with a small ABI.

## 6. Opportunities

- Be the **lightweight** option: a ~2 MB-private-memory service versus hundreds of MB.
- Be **completely free**: audio, screen, game integrations, profiles.
- Replace vendor *configuration* apps, not just lighting (DPI, polling, headset settings).
- **Safety and transparency**: allow-listed device access, sandboxed plugins, verification
  states shown in the UI, no telemetry.
- **Robustness**: atomic updates/rollback, corruption-tolerant configuration, per-device I/O
  isolation so one bad device can't stall the rest.
