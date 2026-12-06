# Hardware compatibility database

**Verified** means a maintainer tested the feature on the physical device and saw the expected
result. **Experimental** means implemented from documented/open-source protocol research and
tested only against mock transports. **Simulated** devices are for development only.

The machine-readable allow-list is `crates/embersync-hw/src/registry.rs`; EmberSync never opens a
USB device that is not listed there.

Last updated: 2026-12-06 (verification on Windows 11, ROG STRIX B550-F GAMING WIFI II).

## Devices

| Manufacturer | Device | Category | Connection | Protocol | Features | Status | Notes / sources |
|---|---|---|---|---|---|---|---|
| ASUS | Aura LED Controller 0B05:1939 | Motherboard | USB HID (MI_02, usage page FF72) | Aura USB (65-byte, `0xEC`) | Onboard LEDs (5 on test board), ARGB header direct control | **Verified** | Firmware AULA3-AR42-0222. ARGB LED count must be set by the user (controller cannot detect it). Flash commit is never sent. OpenRGB research. |
| ASUS | Aura LED Controller 0B05:18F3 / 19AF / 1AA6 / 1BED | Motherboard | USB HID | Aura USB | as above | Experimental | Same protocol per OpenRGB; channel quirk for `AULA3-AR32*` firmware implemented. |
| Razer | Cynosa Lite 1532:023F | Keyboard | USB HID feature reports, **interface 2** | Razer extended matrix, tid 0x3F, LED 0x05 | Backlight colour (direct, NOSTORE), hardware brightness, firmware + serial | **Verified** | Polling-rate query not answered by this model → setting hidden. openrazer/OpenRGB research. |
| SteelSeries | Aerox 5 Wireless 1038:1854 (wired) | Mouse | USB HID output reports, interface 3 | rivalcfg-documented commands | 3-zone lighting, DPI stages, battery/charging | **Verified** | Writes take ~17 ms each → handled by per-device worker. |
| | | | | | Polling rate, sleep/dim timers, save to onboard memory | Experimental | Commands accepted; effect not independently observed. |
| SteelSeries | Aerox 5 Wireless 1038:1852 (2.4 GHz) + Destiny 2 / Diablo IV editions 185C/1860/185E/1862 | Mouse | USB HID | same, `0x40` wireless flag | as above | Experimental | Not tested. |
| SteelSeries | Arctis Pro Wireless 1038:1290 | Headset (base station) | USB HID, interface 0, usage page FF00, report ID 0 + 31 bytes | HeadsetControl-documented | Connection status, battery | **Verified** | Both online (0x04) and offline (0x02) states observed. |
| | | | | | Sidetone (0–9), auto-off (10–90 min) | Experimental | Headset was off during testing. EQ/surround are SteelSeries software DSP: not available. |
| WLED (any) | DDP-capable controller | LED strip | UDP 4048 (LAN) | DDP | Per-LED colour, 1 s keep-alive | Experimental | Tested against a local UDP listener only. |
| EmberSync | Demo keyboard / mouse / mousepad / strip | Virtual | — | — | Lighting, mock DPI/polling/battery | Simulated | Enable in Settings → Demo devices. |

## Known present but unsupported on the test PC

| Device | Why not yet |
|---|---|
| HyperX QuadCast S (0951:171F) | Protocol needs verification (periodic frames); planned next. |
| Crucial Ballistix RGB DDR4 | SMBus — requires a kernel driver, which EmberSync does not install. |
| ASUS Radeon RX 9070 RGB | GPU I²C — requires vendor/driver access; not attempted. |
| SteelSeries Arctis Pro Wireless (1038:1294 audio interface) | Audio device; control happens through 1038:1290. |

## Adding a device

1. Document the protocol source (vendor docs, open-source research) in the driver module header.
2. Add an allow-list entry with exact VID/PID and interface or usage page, `support: Experimental`.
3. Write mock-transport tests for every command, including invalid values.
4. Only after testing on the physical device may the entry be changed to `Verified`, with the
   features tested listed in this table.
