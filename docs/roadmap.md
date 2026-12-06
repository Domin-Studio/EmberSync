# EmberSync roadmap

Living document. Last updated **2026-12-06**. Owner decisions are marked **🟡 needs owner**.

**Goal:** one free, lightweight app that replaces every vendor RGB and peripheral tool, where you
start it and everything is just there.

---

## 1. Where we are now

| Area | State |
|---|---|
| Core | Background service (≈3 MB private memory, 0 % CPU when static), separate UI, crash-safe config, profiles, auto-switch per app |
| Lighting engine | 14 effects, synchronised canvas, per-device/zone overrides, ~30 fps on real hardware, per-device I/O workers |
| Verified hardware | ASUS Aura USB (onboard + ARGB), Razer Cynosa Lite, SteelSeries Aerox 5 (cable + 2.4 GHz), Arctis Pro Wireless (status/battery), HyperX QuadCast S, **Crucial Ballistix RGB RAM ×4** |
| Peripheral settings | DPI stages, polling rate, timers, battery, hardware brightness, sidetone/auto-off (partly verified) |
| RAM | Automatic: detected from SMBIOS → one admin prompt → PawnIO + logon task → works every start. Animated RAM capped at 10 fps (busy-wait cost, see performance.md) |
| Fans & temperatures | **Read-only monitoring** of the NCT6798D (CPU/motherboard/socket temperature, every fan header) on the Home page; CPU temperature also feeds temperature effects. No fan control yet |
| Plugins | Sandboxed WASM effects, SDK with noise/testing helpers, `ember-dev`, 3 examples + **14 official effects** ready to publish, permission review, atomic install/update |
| Themes | 8 built-ins (incl. High Contrast and Colour-Blind Friendly), 8 official marketplace themes ready to publish, live editor, contrast validation, 15 s safety revert |
| Marketplace | GitHub-only, live catalogue repo (`EmberSync-Marketplace`), verified downloads — **empty so far** |
| UI | Polished dashboard, effect gallery with live previews, device pages, top bar; some pages still in the older style |
| Quality | 115+ automated tests, CI green (fmt, clippy `-D warnings`, tests, release build, WASM plugins) |
| Not started | Installer, auto-update, game integrations, macros/remapping, GPU RGB, OpenRGB bridge, fan control |

---

## 2. Now — next steps, in order

| # | Task | Why | Effort |
|---|---|---|---|
| 1 | **One-click installer** (per-user, no admin: copies to `%LOCALAPPDATA%\Programs\EmberSync`, Start-menu entry, start-with-Windows on, launches the app) | "Start the app and everything is there" needs a real install, not a build folder | M |
| 2 | **Move from the test config to the real one** and run EmberSync as the daily driver for a week | Real-world bugs only show up in daily use | S |
| 3 | **24-hour soak test** (`embersync-ctl stats 86400`) — memory trend, handle count, device reconnects | Prove "no leaks, safe to run forever" | S |
| 4 | **RAM refresh setting** (Smooth 10 fps / Eco 4 fps / Static only) and one helper call per frame for all sticks. Animated RAM costs ~17 % of one core in the helper because PawnIO busy-waits on the SMBus | Lightweight promise | S |
| 5 | **Non-blocking setup prompt** — the UI currently freezes while the Windows admin prompt is open | Feels broken for a moment | S |
| 6 | **Finish the UI restyle** — Layout, Profiles, Settings, Integrations onto the new kit (cards, toggles, segmented tabs) | Consistent, premium feel everywhere | M |
| 7 | **Verify the unverified features** on the dev PC: Arctis sidetone/auto-off (headset on), Aerox polling rate/sleep/dim/save | Turn 🧪 into ✅ | S |
| 8 | **Publish the 14 official plugins and 8 themes** as GitHub releases and list them in the marketplace (all packaged and validated) — 🟡 needs owner (releases) | An empty marketplace looks dead | S |
| 9 | **Merge PR #1 to `main`** — 🟡 needs owner | `cargo install --git …` and `ember-dev new` use `main` | — |

## 3. Next — the following few weeks

### Hardware breadth (the moat)
Priority = protocol is documented × we can test it.

| Priority | Family | Notes |
|---|---|---|
| 1 | **OpenRGB SDK bridge** | Instantly reaches every device OpenRGB supports for users who run it; protocol already researched |
| 1 | **Logitech HID++ 2.0** (mice, keyboards, headsets) | Self-describing protocol, huge user base — needs a Logitech device to verify |
| 2 | Razer mice and more keyboards | Same protocol family as the verified Cynosa Lite |
| 2 | SteelSeries Apex keyboards, more Rival/Aerox mice | rivalcfg-documented |
| 2 | Corsair peripherals and RGB RAM (via the new PawnIO path) | Very common |
| 3 | MSI Mystic Light / Gigabyte RGB Fusion 2 / ASRock Polychrome USB | Other motherboard brands |
| 3 | WLED on real hardware | Implemented, never tested on a physical controller |
| 3 | ASUS RX 9070 GPU RGB | Read-only probe found nothing via AMD's API; needs research into a kernel-level I²C path before any write |

### Features
- **Macros and key/button remapping**: hardware (onboard) first, then a software macro engine that is switched off in games (anti-cheat-safe).
- **Game integrations** with official APIs only, starting with CS2 Game State Integration.
- **Plugin device integrations** (`type: "device"`): host-performed HID transfers for VID/PIDs declared in the manifest and approved by the user.
- **Reactive keyboard effects** (ripple on key press) via Raw Input, and per-key layouts.
- **Onboard profile sync** where devices support it.
- **Effect authoring**: a layer/blend system (stack two effects, masks per zone).

### Making it lighter
- **UI renderer**: OpenGL costs ~100 MB working set on AMD (the driver alone maps 80 MB). Try a Direct3D 11 renderer, then a software renderer; target < 60 MB while the window is open.
- Benchmark audio and screen-ambience CPU and optimise if needed.

## 4. Later — the bigger vision
- **Auto-update**: opt-in, from GitHub Releases, signed, with rollback — 🟡 needs owner (release process).
- **Code signing**, so Windows SmartScreen doesn't warn on download — 🟡 needs owner (certificate cost).
- **Firmware info and update checks** where vendors publish images we may use.
- **Localisation** (Polish first, since the dev PC runs a Polish Windows), then more languages.
- **Fan control and curves** — 🟡 needs owner (it writes to the motherboard's fan controller). Plan: per-fan curves from CPU/board temperature, a hard minimum duty (never below 30 %, never stop the CPU fan), restore the BIOS settings on exit, crash or sleep, and a watchdog that hands control back to the BIOS if EmberSync stops responding. USB fan hubs and AIOs as well.
- **Sensors without RGB RAM**: today the one-time helper setup is offered when RGB RAM is detected; add an "Enable fan & temperature monitoring" button so every PC can get it.
- **More monitoring chips**: other Nuvoton NCT67xx and ITE IT86xx/IT87xx (most boards), each verified on real hardware before it is shown.
- **LCD / screen devices** (AIO screens, keyboard displays).
- **Marketplace growth**: featured picks, a "verified creator" program, preview GIFs.

---

## 5. What we can do better

| Area | Today | Better |
|---|---|---|
| **Testing on hardware** | Manual: the developer asks what the lights look like | A repeatable hardware test script (`embersync-ctl selftest`) that walks through each device with clear red/blue/white prompts |
| **Accessibility** | High Contrast and Colour-Blind Friendly themes are built in; some status is still shown by colour alone | Always pair colour with an icon/text; full keyboard navigation |
| **UI tests** | None automated | Snapshot tests of each page with demo devices in CI |
| **Device verification records** | Spread over the compatibility page and commits | A per-device test log (date, firmware, what was checked) |
| **Performance tracking** | Numbers measured by hand | A CI benchmark job that fails if render time or memory regress |
| **Error messages** | Mostly technical | Plain-language messages with a "what to do" line, e.g. "Armoury Crate is also controlling this board — close it" |
| **Conflict detection** | We tell users to close other RGB apps | Detect running SignalRGB / Armoury Crate / iCUE / Synapse and offer to pause them |
| **First-run experience** | Opens straight to Home | A short welcome: detected devices → ARGB LED count → pick a starting effect |
| **ARGB LED count** | Set by hand (the controller can't detect it) | A guided "count your LEDs" flow that lights one LED at a time |
| **Docs** | Thorough but developer-focused | A short user guide (FAQ, troubleshooting) alongside the developer docs |

## 6. Known issues / tech debt

| Issue | Impact | Plan |
|---|---|---|
| UI freezes while the UAC prompt is open | Cosmetic, one-time | Move the elevated launch to a background thread (§2.5) |
| RAM writes are serial, 4 × ~7 ms | Animated RAM effects capped near 30 fps | Batch request (§2.4) |
| UI memory ~100 MB WS / ~180 MB private | Only while the window is open | Lighter renderer (§3) |
| Razer Cynosa Lite polling rate unavailable | Setting hidden | Investigate the Windows-side query; maybe a different command class |
| Arctis sidetone/auto-off, Aerox polling/timers/save unverified | Marked experimental | Verify (§2.7) |
| WLED never tested on hardware | Marked experimental | Needs a WLED controller |
| `ember-dev new` and the SDK git dependency point at `main` | Don't work until PR #1 is merged | Merge (§2.9) |
| Running from `D:\Rust\target` with a test config | Not how users will run it | Installer (§2.1) |
| The UI links the engine for effect previews | Slightly bigger UI binary | Acceptable; revisit if size matters |

## 7. Decisions needed from the owner 🟡

1. Merge PR #1 into `main`.
2. Allow publishing GitHub Releases (14 official plugins + 8 themes are packaged and ready; app releases later).
3. Code-signing certificate: yes/no, and when.
4. Which hardware to buy or borrow for the next device families (one Logitech mouse and one Corsair device would unlock the most users).
5. Licence for reusing Ember Player's D3D11 renderer (Ember Player is GPL-3.0; EmberSync is MIT/Apache) — only if we go the D3D11 route.
6. Fan control: allow EmberSync to write fan speeds (with the safety plan in §4), or keep monitoring only.

## 8. How we'll know it's working

| Metric | Target | Today |
|---|---|---|
| Service memory (private), idle | < 10 MB | ≈3 MB ✅ |
| Service CPU, static colour | ≈ 0 % | 0.05 % of a core (QuadCast keep-alive) ✅ |
| UI memory (working set) while open | < 60 MB | ~100 MB ❌ |
| Install to working lighting | < 2 minutes, ≤ 1 admin prompt | Developer build today ❌ (installer pending) |
| Verified device families | 15+ | 7 |
| 24 h soak: memory growth | < 1 MB | not measured yet |
| Marketplace listings | 10+ | 0 |

## 9. How we work (so the roadmap stays honest)

- Nothing is called "supported" until it's been tested on the physical device; everything else is 🧪.
- One area at a time, committed and pushed often; CI must stay green.
- Performance numbers are measured, not estimated, and written down in `performance.md`.
- No merges, releases, permission changes or new repos without the owner's OK.
