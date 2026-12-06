# Manufacturer software analysis

December 2026. Goal: understand what users rely on in each vendor app, what they dislike, and what
EmberSync must reproduce to let people uninstall it. Complaints are from public posts and are
anecdotal unless several sources agree; vendor statements are quoted as vendor statements.

Status legend for "EmberSync" columns: **Done (verified)** = tested on physical hardware;
**Implemented** = code + mock tests, not hardware-verified; **Planned**; **Not possible** (no
documented or safely understood interface).

---

## Razer Synapse 4

1. **Overview**: Electron-style app (`RazerAppEngine`) plus several background services; account
   sign-in encouraged; modules (Chroma, macros, audio) installed separately.
2. **Devices**: Razer mice, keyboards, headsets, mats, docks, laptops.
3. **Features**: per-key/zone Chroma lighting & Chroma Studio, macros, key/button remap,
   HyperShift secondary layer, DPI stages, polling rate, lift-off/calibration (mouse-mat
   specific), onboard profiles, game mode, battery/sleep, THX Spatial Audio (software), EQ.
4. **Key device settings**: DPI stages, polling rate (up to 8 kHz on some), brightness, sleep
   timer, onboard profile slots.
5. **Communication**: USB HID feature reports, 90-byte report with XOR CRC (well documented by
   openrazer); transaction ID per device family.
6. **Open source**: openrazer (Linux), OpenRGB Razer controller.
7. **Complaints** (recurring): memory growth of `RazerAppEngine` (Insider posts from 0.25–1 GB up
   to 10–18 GB after long uptime), 18+ processes and disk writes, background processes left after
   closing, microstutter. Razer's support page says high memory at startup is expected and
   declines over time.
8. **EmberSync should reproduce**: lighting (Done for Cynosa Lite), hardware brightness (Done),
   polling rate (Implemented — Cynosa Lite does not answer the query, so EmberSync hides it there),
   DPI/polling for mice (Planned), macros/remap (Planned, see input section), battery (Planned).
9. **Limitations**: THX Spatial Audio is proprietary software DSP — **not** reproducible as a
   device setting.
10. **Testing**: Cynosa Lite on dev PC (verified); need a Razer mouse and headset.

Sources: [Synapse 4 memory thread](https://insider.razer.com/razer-support-45/synapse-4-and-chroma-app-extreme-memory-usage-89612),
[18 processes / disk writes](https://insider.razer.com/razer-synapse-3-29/18-razer-processes-with-loads-of-writing-to-my-disks-is-this-normal-67517),
[Synapse 4 performance impact](https://insider.razer.com/general-discussion-6/synapse-4-performance-impact-82244),
[Razer support: why higher memory](https://mysupport.razer.com/app/answers/detail/a_id/14852),
[Windows Forum report (2 GB)](https://windowsforum.com/news/razer-synapse-using-2gb-ram-for-rgb-lighting-windows-11-memory-fixes.446624/).

## SteelSeries GG (Engine, Sonar, Moments)

1. **Overview**: one launcher bundling Engine (devices), Sonar (audio DSP/virtual devices), Moments
   (clip capture) and more; SteelSeries itself recommends enabling only needed apps.
2. **Devices**: Rival/Aerox/Prime mice, Apex keyboards, Arctis headsets, mats.
3. **Features**: lighting, DPI (CPI) presets, polling rate, angle snapping (some), acceleration,
   button remap & macros, OmniPoint actuation/Rapid Trigger (Apex Pro), sleep/dim timers,
   headset sidetone/auto-off/ChatMix, Sonar EQ (software), Moments recording.
4. **Key device settings**: CPI presets, polling, sleep/dim timers, actuation (Apex Pro).
5. **Communication**: HID output/feature reports on a vendor interface; wireless prefix bit
   (mice); headset base stations with their own command sets.
6. **Open source**: rivalcfg (mice), HeadsetControl (headsets), OpenRGB.
7. **Complaints**: bundling of unrelated apps; Moments memory use fixed in release notes; the
   search did not surface reliable sources for an account requirement, so none is claimed here.
8. **EmberSync should reproduce**: Aerox 5 lighting (Done), DPI stages (Done), battery (Done),
   polling rate & timers (Implemented — command accepted by hardware, effect not observable in
   test), save to onboard memory (Implemented), button remap (Planned: protocol not fully
   verified); Arctis Pro Wireless status/battery (Done), sidetone & auto-off (Implemented,
   untested — headset was off during testing).
9. **Limitations**: Sonar EQ/spatial audio is software DSP, not a device setting — not reproduced.
10. **Testing**: Aerox 5 (wired) and Arctis Pro Wireless on the dev PC; need the 2.4 GHz dongle
    path, an Apex keyboard.

Sources: [GG release notes index](https://techblog.steelseries.com/), [rivalcfg](https://github.com/flozz/rivalcfg),
[HeadsetControl](https://github.com/Sapd/HeadsetControl).

## HyperX NGENUITY

1. **Overview**: Microsoft Store app; a new 2025 NGENUITY replaced the legacy 2020–2025 version.
2. **Devices**: Pulsefire mice, Alloy keyboards, Cloud headsets, QuadCast S/2S microphones.
3. **Features**: lighting, DPI, macros/remap, game mode, mic lighting & mute behaviour.
4. **Communication**: HID; the QuadCast S RGB needs periodic frames (reverts otherwise — per
   OpenRGB research; to be verified).
5. **Open source**: OpenRGB HyperX controllers.
6. **Complaints**: freezes/crashes (Steam, Reddit), QuadCast 2S mute issues fixed by uninstalling,
   lighting reverting on Alloy keyboards. Only the RGB QuadCast S (not the red original) supports
   software control (HyperX moderator).
7. **EmberSync should reproduce**: QuadCast S lighting (Planned — device present on dev PC, protocol
   not yet confirmed).
8. **Testing**: QuadCast S on dev PC.

Sources: [HyperX NGENUITY](https://hyperx.com/pages/ngenuity),
[r/HyperX: QuadCast not recognised](https://axebps-redlib.hf.space/r/HyperX/comments/1hp34r8/ngenuity_software_doesnt_recognize_quadcast),
[r/HyperX: QuadCast 2S crashing](https://redlib.hyperreal.coffee/r/HyperX/comments/1iwl2vk/hyperx_quadcast_2s_ngenuity_crashing),
[Steam: NGenuity freezes PC](https://steamcommunity.com/discussions/forum/11/4362372646218488979).

## Logitech G HUB

1. **Overview**: Electron-style app + `lghub_agent`/updater.
2. **Devices**: G-series mice, keyboards, headsets, wheels, LIGHTSPEED receivers.
3. **Features**: DPI, report rate, onboard memory mode, G-Shift, macros, LIGHTSYNC, Blue VO!CE
   (software), EQ.
4. **Communication**: Logitech **HID++ 2.0** feature-based protocol over USB/receiver — publicly
   researched (Solaar, libratbag) and self-describing (feature discovery), which makes it a strong
   candidate for broad support.
5. **Complaints**: `lghub.exe` randomly using 60–120% of a core (Steam, Blizzard forum);
   workaround is onboard memory + disabling launch at startup. Logitech's notes list memory-leak
   fixes in the updater.
6. **EmberSync should reproduce**: DPI, report rate, onboard profiles, lighting via HID++ (Planned,
   high priority once test hardware is available). Logitech documents that complex macros need
   G HUB running — EmberSync would need its own software macro engine for those.
7. **Testing**: no Logitech hardware on the dev PC — **cannot be verified yet**.

Sources: [Blizzard forum PSA](https://us.forums.blizzard.com/en/wow/t/psa-logitech-g-hub-cpu-bug/798091),
[Steam: G HUB CPU usage](https://steamcommunity.com/discussions/forum/11/3315110799617977308),
[Logitech G HUB FAQ](https://support.logi.com/hc/articles/4461144061975-Logitech-G-HUB-FAQs).

## Corsair iCUE

1. **Overview**: large .NET/Qt app + Corsair Service; plugins per device family.
2. **Devices**: keyboards, mice, headsets, fans/hubs (Commander), AIOs, RAM (Vengeance RGB via SMBus).
3. **Features**: lighting & Murals, fan curves, AIO pump/LCD, macros, DPI, sensors.
4. **Communication**: USB HID (peripherals, Commander), SMBus for RAM.
5. **Complaints**: iCUE 5 idle CPU 7–9% (forum), long-running "high CPU" threads since 2019,
   disabling Corsair Service as workaround; a 2024 NVIDIA driver interaction spiking CPU.
6. **EmberSync should reproduce**: peripheral lighting/DPI (Planned); RAM requires SMBus — **not
   possible without a kernel driver** (see competitor analysis).
7. **Testing**: no Corsair hardware on the dev PC.

Sources: [iCUE v5 CPU usage](https://forum.corsair.com/forums/topic/189528-icue-v5-cpu-usage-10-or-higher/),
[High CPU thread](https://forum.corsair.com/forums/topic/153691-corsair-are-you-ever-gonna-fix-the-high-cpu-usage/),
[TweakTown NVIDIA/iCUE](https://www.tweaktown.com/news/101298/corsair-icue-eating-your-cpu-alive-nvidias-new-gpu-driver-has-nasty-bug-but-theres-fix/index.html).

## ASUS Armoury Crate

1. **Overview**: hub app + many services (Armoury Crate Service, ASUS Framework Service, Aura
   Service, ROG Live Service…); a dedicated uninstall tool is required for clean removal.
2. **Devices**: ASUS motherboards (Aura USB/SMBus), GPUs, ROG peripherals, laptops.
3. **Features**: Aura Sync lighting, fan control (motherboard), driver/BIOS updates, peripherals.
4. **Communication**: Aura **USB** controller (HID, documented by OpenRGB) on many boards; older
   boards and GPUs use SMBus/I²C.
5. **Complaints**: hard to uninstall ("whack-a-mole"), background services that can't be disabled,
   lighting stuck on defaults, conflicts with other RGB apps.
6. **EmberSync**: Aura USB mainboard lighting incl. ARGB headers — **Done (verified)** on
   ROG STRIX B550-F GAMING WIFI II (controller 0B05:1939, firmware AULA3-AR42-0222). Fan control
   and BIOS updates are out of scope (SuperIO access needs a driver).
7. **Testing**: verified on dev PC.

Sources: [ASUS clean uninstall guide](https://rog.asus.com/articles/guides/how-to-cleanly-uninstall-and-reinstall-armoury-crate),
[Armoury Crate FAQ (services)](https://www.asus.com/support/faq/1041654/),
[ROG forum: breaks itself](https://rog-forum.asus.com/t5/armoury-crate/i-swear-to-dog-that-armoury-crate-breaks-itself-upon-install/td-p/1080781).

## MSI Center / Mystic Light, Gigabyte Control Center / RGB Fusion, ASRock Polychrome, NZXT CAM, Cooler Master MasterPlus, Glorious CORE, Roccat Swarm

Researched at overview level only; no hardware available. All have public protocol research in
OpenRGB (USB HID for MSI Mystic Light 185-byte/162-byte controllers, Gigabyte RGB Fusion 2 USB
(ITE), ASRock Polychrome (USB and SMBus), NZXT Hue/Kraken HID, Cooler Master ARGB/RGB controllers,
Glorious Model O/D (Sinowealth), Roccat Vulcan/Kone). These are **Planned** and will be added as
experimental drivers only with clear labelling, and verified when hardware is available.

---

## Cross-cutting: input remapping and macros

- **Hardware remapping/onboard macros** (preferred): stored in the device, works without
  EmberSync and does not touch the OS input stack. Requires per-device protocol work.
- **Software remapping/macros** needs a low-level keyboard hook or a filter driver. EmberSync will
  *not* install an input filter driver, and will not inject input into protected/anti-cheat
  processes. A software macro engine using documented user-mode APIs (`SendInput`) is planned for
  non-game use; it will be disabled while a foreground app is in a user-defined "game" list.
- Nothing in EmberSync will be designed to bypass anti-cheat or automate gameplay.

## Cross-cutting: firmware updates

EmberSync shows firmware versions where the device reports them (Aura, Razer). Flashing firmware
needs vendor images that cannot be redistributed and vendor-specific bootloader protocols; a wrong
flash can brick hardware. **Firmware flashing is not implemented** and will only be considered per
device with vendor-published images and an explicit confirmation flow.

## Feature replacement matrix (devices on the dev PC)

| Device | Feature | Vendor app | EmberSync |
|---|---|---|---|
| ASUS B550-F Aura USB | Onboard RGB, ARGB header | Armoury Crate | **Fully supported (verified)** |
| | 12 V RGB headers | Armoury Crate | Not supported yet |
| | Fan control | Armoury Crate | Not applicable (needs SuperIO driver) |
| Razer Cynosa Lite | Backlight colour/effects | Synapse | **Fully supported (verified)** |
| | Hardware brightness | Synapse | **Fully supported (verified)** |
| | Polling rate | Synapse | Not supported (device does not answer the documented query) |
| | Macros / remap | Synapse | Planned |
| SteelSeries Aerox 5 | Lighting (3 zones) | GG | **Fully supported (verified)** |
| | DPI stages | GG | **Fully supported (verified)** |
| | Polling rate, sleep/dim timers | GG | Experimental (command accepted, effect not observable) |
| | Battery | GG | **Fully supported (verified)** |
| | Save to onboard memory | GG | Experimental |
| | Button remap | GG | Planned |
| Arctis Pro Wireless | Connection + battery | GG | **Fully supported (verified)** |
| | Sidetone, auto-off | GG | Experimental (headset was off during test) |
| | Sonar EQ / surround | GG (Sonar) | Not applicable (software DSP) |
| HyperX QuadCast S | Mic RGB | NGENUITY | Planned |
