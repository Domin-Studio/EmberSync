# Hardware compatibility

Devices are grouped by category. Within each category, entries are sorted by manufacturer, then
model.

## How to read this page

| Status | Meaning |
|---|---|
| ✅ **Verified** | Tested by a maintainer on the physical device, and the result was confirmed by eye or by read-back. |
| 🧪 **Experimental** | Implemented from documented or open-source protocol research. Tested only against mock transports. |
| 🔜 **Planned** | Protocol researched; driver not written yet. |
| ⛔ **Not supported yet** | Blocked by a technical or safety limitation, explained in the notes. |

Per-feature marks inside the tables use the same symbols. EmberSync only opens USB devices listed
in the allow-list (`crates/embersync-hw/src/registry.rs`) and never sends anything to unknown
hardware.

Last verification run: **2026-12-06**, Windows 11, ASUS ROG STRIX B550-F GAMING WIFI II.

---

## Motherboards

| Manufacturer | Model / controller | USB ID | Interface | Features | Status | Notes |
|---|---|---|---|---|---|---|
| ASUS | Aura LED Controller (mainboard) | `0B05:1939` | HID, MI_02, usage page `FF72` | ✅ Onboard LEDs · ✅ ARGB header (direct, per-LED) · ✅ Firmware version | ✅ Verified | Firmware `AULA3-AR42-0222`, 5 onboard LEDs + 1 ARGB header on the test board. ARGB LED count is set by the user (the controller can't detect it). The flash-commit command is never sent. |
| ASUS | Aura LED Controller (mainboard) | `0B05:18F3`, `0B05:19AF`, `0B05:1AA6`, `0B05:1BED` | HID, usage page `FF72` | 🧪 Onboard LEDs · 🧪 ARGB headers | 🧪 Experimental | Same protocol. Firmware `AULA3-AR32*` channel ordering handled. |
| ASUS | 12 V RGB headers (Aura USB) | — | — | — | 🔜 Planned | Non-addressable headers on the same controller. |
| MSI | Mystic Light USB controllers | various | HID | — | 🔜 Planned | Protocol documented by OpenRGB. |
| Gigabyte | RGB Fusion 2 USB (ITE) | various | HID | — | 🔜 Planned | Protocol documented by OpenRGB. |
| ASRock | Polychrome USB | various | HID | — | 🔜 Planned | SMBus variants: see *Memory* for the bus limitation. |

## Graphics cards

| Manufacturer | Model | Bus | Features | Status | Notes |
|---|---|---|---|---|---|
| ASUS | Radeon RX 9070 (PCI 1002:7550, subsystem 1043:0618) | GPU I²C | — | ⛔ Not supported yet | **Read-only probe 2026-12-06:** through the AMD driver's I²C API (ADL), no device answered on any of 8 I²C lines at the known ASUS Aura GPU addresses (0x29, 0x2A, 0x67, 0x68); the Aura signature `0x1589` was not found. No write was issued. OpenRGB also has no RDNA 4 ASUS support. Next option is a kernel-level GPU I²C path, which needs further research before anything is written to the card. |

## Memory (RAM)

| Manufacturer | Model | Bus | Features | Status | Notes |
|---|---|---|---|---|---|
| Crucial | Ballistix RGB DDR4 (BL8G32C16U4WL) | SMBus via PawnIO (elevated helper) | ✅ 8-LED direct colour per stick · ✅ Controller identification + firmware date · ✅ Automatic setup (driver + logon task, one admin prompt) | ✅ Verified | Verified 2026-12-06 on 4 sticks (SMBus 0x39, 0x3A, 0x21, 0x23). Detected from SMBIOS part numbers before any driver is installed. SPD addresses are write-protected in code. Each stick write takes ~7 ms. |
| Corsair, G.Skill, Kingston, TeamGroup, ADATA | RGB DDR4/DDR5 | SMBus via PawnIO | — | 🔜 Planned | The PawnIO path now exists; each controller family needs its own protocol and verification. |

## Keyboards

| Manufacturer | Model | USB ID | Interface | Features | Status | Notes |
|---|---|---|---|---|---|---|
| Razer | Cynosa Lite | `1532:023F` | HID feature reports, **MI_02** (usage page `0001`/`0002`) | ✅ Backlight colour (direct, NOSTORE) · ✅ Hardware brightness · ✅ Firmware + serial · ⛔ Polling rate | ✅ Verified | This model doesn't answer the documented polling-rate query, so the setting is hidden. Interfaces 0/1 reject feature reports on Windows. |
| Razer | Other extended-matrix keyboards | various | HID | — | 🔜 Planned | Same protocol family; transaction IDs per model. |
| SteelSeries, Logitech, Corsair, HyperX, Wooting, Keychron | various | various | HID | — | 🔜 Planned | See [manufacturer analysis](../research/manufacturer-software-analysis.md). |

## Mice

| Manufacturer | Model | USB ID | Interface | Features | Status | Notes |
|---|---|---|---|---|---|---|
| SteelSeries | Aerox 5 Wireless — cable | `1038:1854` | HID output reports, MI_03 | ✅ 3-zone lighting · ✅ DPI stages · ✅ Battery + charging · 🧪 Polling rate · 🧪 Sleep / dim timers · 🧪 Save to onboard memory | ✅ Verified | Each write takes ~17 ms; handled by a dedicated device worker. Current DPI can't be read back from the mouse. |
| SteelSeries | Aerox 5 Wireless — 2.4 GHz dongle | `1038:1852` | HID output reports, MI_03 | ✅ 3-zone lighting · ✅ DPI stages · ✅ Battery + charging · 🧪 Polling rate · 🧪 Sleep / dim timers · 🧪 Save to onboard memory | ✅ Verified | Wireless commands use the `0x40` prefix. Hot-plug from cable to dongle observed working. |
| SteelSeries | Aerox 5 Wireless Destiny 2 / Diablo IV editions | `1038:185E`, `1038:1862`, `1038:185C`, `1038:1860` | HID, MI_03 | 🧪 as above | 🧪 Experimental | Same protocol. |
| Razer, Logitech (HID++ 2.0), Corsair, Glorious, Zowie, Endgame Gear, Pulsar, Lamzu | various | various | HID | — | 🔜 Planned | Logitech HID++ is the highest-priority next family. |

## Headsets

| Manufacturer | Model | USB ID | Interface | Features | Status | Notes |
|---|---|---|---|---|---|---|
| SteelSeries | Arctis Pro Wireless (base station) | `1038:1290` (control) and `1038:1294` (USB audio) | HID MI_00, usage page `FF00`, report ID 0 + 31 bytes | ✅ Connection status (online/offline both observed) · ✅ Battery · 🧪 Sidetone · 🧪 Auto-off timer | ✅ Verified | `1038:1294` is the same base station's audio interface — EmberSync controls the whole device through `1038:1290`, so it appears once. EQ/surround are SteelSeries software DSP, not device settings. |
| Razer, HyperX, Logitech, Corsair, ASUS | various | various | HID | — | 🔜 Planned | Mostly battery/sidetone/lighting via HID. |

## Microphones

| Manufacturer | Model | USB ID | Interface | Features | Status | Notes |
|---|---|---|---|---|---|---|
| HyperX | QuadCast S | `0951:171F` | HID feature reports, MI_00, usage page `FF90` | ✅ Top + bottom lighting (direct) | ✅ Verified | The mic reverts to its own lighting without frames; a 1 s refresh held the colour steadily (idle cost ~0.05 % of one core). The save-to-device sequence is never sent. `0951:171D` is its audio interface. |
| HyperX | QuadCast S (HP-branded) | `03F0:0F8B`, `03F0:068C`, `03F0:0294`, `03F0:028C`, `03F0:048C`, `03F0:0D8B` | HID, MI_00 | 🧪 Lighting | 🧪 Experimental | Same protocol per OpenRGB. |

## LED strips and controllers

| Manufacturer | Model | Connection | Features | Status | Notes |
|---|---|---|---|---|---|
| WLED (any DDP-capable controller) | — | UDP 4048 on your LAN | 🧪 Per-LED colour, 1 s keep-alive | 🧪 Experimental | Tested against a local UDP listener only. Added on the Integrations page. |
| ASUS | ARGB header strips/fans | via the Aura motherboard controller | ✅ Per-LED | ✅ Verified | Tested with 60 LEDs configured on the test board. |

## Mousepads, cooling and other accessories

| Manufacturer | Model | Status | Notes |
|---|---|---|---|
| Razer, SteelSeries, Corsair | RGB mousepads | 🔜 Planned | HID; usually simple zone protocols. |
| NZXT, Corsair, Lian Li, Cooler Master, DeepCool, Arctic | Fan/RGB hubs, AIOs | 🔜 Planned | USB HID hubs are feasible. |

## Fans and temperatures (motherboard monitoring)

Through the same elevated helper and signed PawnIO driver as RAM lighting (module `LpcIO.bin` from
the same checksum-pinned release). Fan **control** is opt-in per fan (Cooling page) with hard safety
limits: CPU fan ≥ 40 %, others ≥ 30 %, all controlled fans 100 % at 85 °C CPU, BIOS control restored
on BIOS mode, exit, a 15 s lease timeout, or a panic. A write allow-list
(`superio::Guarded`) permits only the read sequence plus the mode and duty registers of fans whose
BIOS values were saved first, and never a duty below the minimum.

| Chip | Boards | Status | Notes |
|---|---|---|---|
| Nuvoton NCT6798D (ID 0xD42B) | ASUS AM4 (dev PC); common on ASUS/ASRock/MSI B550, X570, Z490, Z590 | ✅ Verified (monitoring + fan control) | Fan control verified 2026-12-06 on CPUFAN: 100 % → 1,205 rpm; a 10 % request clamped to 40 % (565 rpm) with a 3 %/s ramp; BIOS mode restored the BIOS curve; killing the service restored BIOS control after the 15 s lease. Fan RPM checked against two independent register maps (count registers 0x4B0… and direct registers 0x4C0… agree within 1 rpm). Temperatures shown: CPU (PECI), motherboard (SYSTIN), CPU socket (CPUTIN). AUX inputs are hidden because their wiring differs per board (unconnected ones read e.g. 88 °C or −61 °C). |
| Other Nuvoton NCT67xx, ITE IT86xx/IT87xx, Fintek | most other boards | 🔜 Planned | The helper logs the chip ID; nothing is read until the chip is mapped and tested. |

## Simulated devices

| Model | Features | Status |
|---|---|---|
| Demo keyboard (22×6), mouse, mousepad, LED strip | Lighting; mock DPI/polling/battery | Simulated — enable under Settings → Demo devices. |

---

## Adding a device

1. Document the protocol source (vendor docs, open-source research) in the driver's module header.
2. Add an allow-list entry with the exact VID/PID and interface or usage page, `support: Experimental`.
3. Write mock-transport tests for every command, including invalid values.
4. Only after testing on the physical device may the entry become `Verified`, with the tested
   features listed in this page under the right category.
