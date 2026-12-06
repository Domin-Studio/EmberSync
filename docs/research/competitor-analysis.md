# Competitor and open-source analysis

December 2026. Covers the projects whose public work informed EmberSync's protocol knowledge,
and how EmberSync relates to them legally and technically.

## OpenRGB

- **What**: open-source, cross-platform RGB control (C++/Qt), GPL-2.0-or-later.
  <https://openrgb.org/> · source on GitLab (`CalcProgrammer1/OpenRGB`).
- **Strengths**: by far the broadest open device support; documented network SDK (TCP 6742)
  that other apps can use as a backend; per-controller C++ classes with clear protocol code.
- **Weaknesses**: SMBus access historically through **WinRing0**, a driver Microsoft Defender now
  flags as `VulnerableDriver:WinNT/Winring0` (CVE-2020-14979 / CVE-2021-41285). OpenRGB is moving to
  **PawnIO** (signed per-platform modules, requires admin); at the time of the merge request,
  PawnIO lacked parity (e.g. Nuvoton SMBus), and users reported RAM no longer detected on an RC.
- **What EmberSync learned** (protocol facts only, re-implemented in Rust, no code copied):
  ASUS Aura USB mainboard protocol (report layout, config table offsets, direct mode, channel
  numbering, the firmware `AULA3-AR32` channel quirk, and the flash-commit command to *avoid*);
  the Razer device table (transaction IDs, LED IDs, matrix sizes).
- **Planned integration**: an optional **OpenRGB SDK bridge** (client of the documented TCP
  protocol) so users who already run OpenRGB can drive its devices from EmberSync. Not implemented
  yet; the config schema (`openrgb` section) is reserved.

Sources: [OpenRGB SDK documentation](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md),
[WinRing0 incident issue](https://gitlab.com/CalcProgrammer1/OpenRGB/-/issues/2227),
[PawnIO merge request](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/2778),
[Microsoft Defender alert](https://support.microsoft.com/windows/security/threat-malware-protection/microsoft-defender-antivirus-alert-vulnerabledriver-winnt-winring0),
[GamersNexus on WinRing0](https://gamersnexus.net/features/insecure-code-vs-entire-rgb-industry-winring-0-driver-ft-wendell-level1-techs).

## openrazer

- **What**: Linux kernel drivers + daemon for Razer devices, GPL-2.0-or-later.
- **Learned**: the 90-byte Razer report layout, CRC (XOR of bytes 2..88), status codes,
  extended-matrix commands (static, custom frame, activate custom effect, brightness), polling
  rate and firmware/serial queries, per-device transaction IDs.
- **Windows difference found during EmberSync testing**: on Windows the Cynosa Lite only accepts
  feature reports on interface **2** (HID usage page 0x0001/usage 0x0002) — interfaces 0/1 return
  `ERROR_INVALID_FUNCTION`. Verified on hardware 2026-12-06.

## rivalcfg

- **What**: Python CLI for SteelSeries mice (WTFPL).
- **Learned**: Aerox 5 Wireless commands (colour, DPI presets with the TrueMove Air lookup table,
  polling rate, sleep/dim timers, save-to-memory, battery), wired vs 2.4 GHz PIDs and the `0x40`
  wireless flag. EmberSync's implementation is Rust; no Python ships with EmberSync.

## HeadsetControl

- **What**: C++ headset utility (GPL-3.0).
- **Learned**: Arctis Pro Wireless base-station commands (status, battery, sidetone, inactive
  time, save state) and their value ranges.
- **Windows difference found during EmberSync testing**: the base station ignores writes unless
  prefixed with report ID `0x00` (32-byte write). Verified on hardware.

## WLED / DDP

- WLED listens for **DDP** on UDP 4048; protocol per 3waylabs spec. EmberSync implements a DDP
  sender (header, 480-LED chunking, push flag, 1 s keep-alive). Tested against a local UDP
  listener; **not** tested against a physical WLED controller.
  Sources: [WLED DDP](https://kno.wled.ge/interfaces/ddp/), [UDP realtime](https://kno.wled.ge/interfaces/udp-realtime/).

## SignalRGB

See [signalrgb-analysis.md](signalrgb-analysis.md). Its device plugins are JavaScript files; its
effects are HTML/JS pages rendered by an embedded browser engine.

## Manufacturer applications

See [manufacturer-software-analysis.md](manufacturer-software-analysis.md).

## Licensing position

EmberSync is MIT OR Apache-2.0. GPL projects (OpenRGB, openrazer, HeadsetControl) were read to
learn *facts about hardware protocols* (byte values, offsets, command sequences); EmberSync's code
is an independent implementation written from those facts, with sources credited in each driver's
module documentation. No source code, firmware or binaries from these projects are included.
