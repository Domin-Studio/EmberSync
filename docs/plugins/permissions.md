# Plugin permissions

A plugin can use a permission only if it is **requested in its manifest and granted by the user**
(requested ∩ granted). Checks happen inside each host function on every call, so revoking a
permission takes effect on the next reload without reinstalling.

| Permission | Host functions | Denied result | Sensitive |
|---|---|---|---|
| `effects.register` | (required to load at all) | plugin not loaded | no |
| `audio.read` | `audio_level`, `audio_bands` | `-1` / `None` | **yes** |
| `screen.read` | `screen_sample` | `-1` / `None` | **yes** |
| `sensors.read` | `sensor` | `NaN` / `None` | no |
| `storage` | `storage_get`, `storage_set` | `-1` / `Err(-1)` | no |
| `devices.read` | reserved | — | no |
| `log` | always allowed, rate-limited to 100 lines / 10 s | — | — |

Sensitive permissions are **unticked by default** in the install dialog and shown in the warning
colour. On updates, previously granted permissions stay granted; a newly requested permission is
not granted until the user ticks it.

## What no permission can give

- File system access (outside the 64 KiB private store), network access, process creation,
  registry access, other plugins' data, raw USB/HID access, clipboard, keyboard/mouse input.
  These host functions simply don't exist.

## Data exposure per permission

- `audio.read`: 16 band levels + 1 overall level, already reduced; no samples, no microphone.
- `screen.read`: one pixel at a time from a ≈64-pixel-wide downscaled copy of the main display.
- `sensors.read`: CPU load %, memory load %, ACPI thermal-zone °C.
- `storage`: a JSON map of strings in `%APPDATA%\EmberSync\plugins\data\<id>\storage.json`,
  written at most every 2 s.

## Reviewing and revoking

*Marketplace → Installed* lists each plugin's requested permissions with checkboxes. Unticking one
saves immediately and reloads the plugin.
