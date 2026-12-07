# EmberSync roadmap

Living document. Last updated **2026-12-07**. Owner decisions are marked **🟡 needs owner**.

**Goal:** one free, lightweight app that replaces every vendor RGB, fan and peripheral tool, at
least as polished as SignalRGB, where you start it and everything is just there.

---

## 1. Where we are now

| Area | State |
|---|---|
| Core | Background service (≈4 MB private memory, 0 % CPU when static or paused), separate UI, crash-safe config with backups, profiles, auto-switch per app, reset to defaults |
| Lighting engine | 14 built-in effects + 17 plugin effects, synchronised canvas, per-device/zone overrides, ~30 fps, per-device I/O workers |
| Playback | Pause (zero CPU), next / previous / shuffle, rotation timer that runs with the window closed, favourites |
| Verified hardware | ASUS Aura USB (onboard + ARGB), Razer Cynosa Lite, SteelSeries Aerox 5 (cable + 2.4 GHz), Arctis Pro Wireless (status/battery), HyperX QuadCast S, Crucial Ballistix RGB RAM ×4, Nuvoton NCT6798D fans + temperatures |
| Cooling | Monitoring + fan control: BIOS / fixed / curve (presets + draggable editor), hard safety limits, lease watchdog — verified on hardware |
| Monitoring | Gauges and 2-minute charts: CPU temperature, CPU load, memory, fans, EmberSync's own memory |
| Peripheral settings | DPI stages, polling rate, timers, battery, hardware brightness, sidetone/auto-off (partly verified) |
| Plugins & themes | Sandboxed WASM plugins, SDK, `ember-dev`; 8 built-in themes (incl. High Contrast, Colour-Blind Friendly) |
| Marketplace | `EmberSync-Marketplace`: one folder per plugin/theme, PR → CI builds → merged = live in the app. 25 listings |
| UI | Now-playing bar, big live effect canvas, settings cards with colour editor, Layout editor, Monitoring, Cooling, Device inspector, Settings categories |
| Quality | 144 automated tests, CI green in both repos |

---

## 2. Now — next steps, in order

| # | Task | Why | Size |
|---|---|---|---|
| 1 | **One-click installer** (per-user, no admin: `%LOCALAPPDATA%\Programs\EmberSync`, Start menu, start with Windows, launches the app) | "Start it and everything is there" needs a real install | M |
| 2 | **Daily-driver week** on the dev PC with the real config instead of the test one | Real bugs only show up in daily use | S |
| 3 | **24-hour soak test** — memory trend, handles, device reconnects, fan lease | Prove "safe to run forever" | S |
| 4 | **RAM: one helper call per frame for all sticks** (Eco/Balanced/Smooth already shipped) | Animated RAM still costs ~17 % of a core at Smooth | S |
| 5 | **Verify unverified settings**: Arctis sidetone/auto-off, Aerox polling/sleep/dim/save | Turn 🧪 into ✅ | S |
| 6 | **Fan curves per temperature source** (CPU or motherboard) | Case fans should follow the board, not the CPU | S |

## 3. UI track — SignalRGB-level polish

Done on 2026-12-06/07: now-playing bar, collapsible sidebar, big live canvas, settings cards,
inline colour editor, Monitoring dashboard, draggable fan curves, device Inspector, ARGB
components, Settings categories, first-run welcome, Marketplace spotlight, "installed — customise?"
prompt.

| # | Next | Notes |
|---|---|---|
| ✅ | **Command palette** (Ctrl+K or the Search button) — shipped 2026-12-07 | Pages, effects, devices, profiles and actions (pause, next, lights on/off) |
| 2 | **Effect canvas modes**: "Effect preview" ↔ "My devices" toggle on the big canvas | See the effect vs. see your desk |
| 3 | **Monitoring widgets you can add/remove and reorder** | Like the reference "Add widget" |
| 4 | **Device images** (simple vector silhouettes per kind) in Devices and Layout | Recognisable at a glance |
| 5 | **Mini-player window** (always on top, tiny now-playing + brightness) | Quick control while gaming |
| 6 | **Keyboard navigation and focus rings everywhere** | Accessibility |
| 7 | **Snapshot tests of every page** with demo devices in CI | Catch UI regressions automatically |
| 8 | **Lighter UI renderer** (Direct3D 11 or software) — target < 60 MB while open | Today ~100 MB working set (OpenGL driver) |

## 4. Next — hardware and features

### Hardware breadth (priority = documented protocol × we can test it)

| Priority | Family | Notes |
|---|---|---|
| 1 | **OpenRGB SDK bridge** | Instantly reaches everything OpenRGB supports |
| 1 | **Logitech HID++ 2.0** | Huge user base — needs one Logitech device to verify |
| 2 | Razer mice, more Razer keyboards | Same protocol as the verified Cynosa Lite |
| 2 | SteelSeries Apex keyboards, more Rival/Aerox mice | rivalcfg-documented |
| 2 | Corsair peripherals and Corsair/Kingston RGB RAM (PawnIO path) | Very common |
| 2 | **More monitoring chips**: other Nuvoton NCT67xx, ITE IT86xx/IT87xx | Most boards; read-only first, each verified before shown |
| 3 | MSI Mystic Light, Gigabyte RGB Fusion 2, ASRock Polychrome USB | Other board brands |
| 3 | USB fan hubs and AIOs (Corsair Commander, NZXT, Lian Li) | Fans beyond the motherboard |
| 3 | WLED on real hardware; ASUS RX 9070 GPU RGB (research first, no writes without approval) | |

### Features
- **Sensors on every PC**: offer "Enable fan & temperature monitoring" even without RGB RAM.
- **Macros and key remapping**: onboard first, then a software engine that is off in games (anti-cheat-safe).
- **Game integrations** with official APIs only, starting with CS2 Game State Integration.
- **Reactive keyboard effects** (ripple on key press) and per-key layouts.
- **Effect layers**: stack two effects, masks per zone.
- **Plugin device integrations** (`type: "device"`) for VID/PIDs declared in the manifest.

## 5. Later — the bigger vision
- **Auto-update** from GitHub Releases, signed, with rollback — 🟡 needs owner.
- **Code signing** so SmartScreen doesn't warn — 🟡 needs owner (certificate cost).
- **Localisation** (Polish first), then more languages.
- **LCD / screen devices** (AIO screens, keyboard displays).
- **Marketplace growth**: preview GIFs, verified creators, ratings without accounts.

---

## 6. What we can do better

| Area | Today | Better |
|---|---|---|
| Testing on hardware | Manual checks with red/blue/white prompts | `embersync-ctl selftest` that walks every device |
| Accessibility | Colour-blind and high-contrast themes; some status is colour-only | Always pair colour with icon/text; keyboard navigation |
| Error messages | Mostly technical | Plain language + "what to do" |
| Conflict detection | We tell users to close other RGB apps | Detect SignalRGB / Armoury Crate / iCUE / Synapse and offer to pause them |
| ARGB LED count | Components or typed total | Guided "count your LEDs" that lights one LED at a time |
| Docs | Developer-focused | Short user guide (FAQ, troubleshooting) |

## 7. Known issues / tech debt

| Issue | Impact | Plan |
|---|---|---|
| Animated RAM ≈17 % of a core at Smooth (PawnIO busy-waits on SMBus) | CPU while RAM animates | Batched writes (§2.4); Eco setting today |
| UI memory ~100 MB WS / ~180 MB private | Only while the window is open | Lighter renderer (§3.8) |
| The first click after the window opens only focuses it | Feels unresponsive once | Investigate egui/winit focus handling |
| Razer Cynosa Lite polling rate unavailable | Setting hidden | Investigate the query |
| Arctis sidetone/auto-off, Aerox timers unverified; WLED untested | Marked experimental | Verify (§2.5) |
| Running from a build folder with a test config | Not how users run it | Installer (§2.1) |

## 8. Decisions needed from the owner 🟡

1. App releases (installer, auto-update) when ready.
2. Code-signing certificate: yes/no, and when.
3. Hardware to buy or borrow next (one Logitech mouse + one Corsair device unlock the most users).
4. Merge `dev` into `main` again (many improvements since PR #1).

## 9. How we'll know it's working

| Metric | Target | Today |
|---|---|---|
| Service memory (private), idle | < 10 MB | ≈4 MB ✅ |
| Service CPU, static or paused | ≈ 0 % | 0 % ✅ |
| UI memory while open | < 60 MB | ~100 MB ❌ |
| Install to working lighting | < 2 min, ≤ 1 admin prompt | Developer build ❌ |
| Verified device families | 15+ | 8 |
| 24 h soak memory growth | < 1 MB | not measured |
| Marketplace listings | 10+ | 25 ✅ |

## 10. How we work

- Nothing is "supported" until tested on the physical device; everything else is 🧪.
- Small steps, committed and pushed often; CI must stay green.
- Performance numbers are measured, not estimated (`performance.md`).
- No merges, releases, permission changes or new repos without the owner's OK.
