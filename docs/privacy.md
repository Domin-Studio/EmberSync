# Privacy

- **No telemetry.** EmberSync collects nothing and has no analytics code.
- **No account.** Nothing requires signing in.
- **Service networking:** the background service opens no network connections, except UDP to
  network lighting devices (e.g. WLED) that *you* add, on your local network.
- **UI networking:** the UI connects only to GitHub (`github.com`, `api.github.com`,
  `raw.githubusercontent.com` and GitHub's asset hosts), and only when you open the marketplace,
  refresh it, view a preview image, install, or check for updates. No token is sent; requests are
  anonymous. Responses are cached locally.
- **Audio:** the audio-reactive effects read system output via WASAPI loopback and reduce it to 16
  loudness bands in memory. Nothing is recorded or stored. Capture runs only while such an effect
  is active. The microphone is never opened.
- **Screen:** screen ambience reads a ≈64-pixel-wide downscaled copy of your main display in
  memory, only while that effect is active. Nothing is saved.
- **Foreground app:** to auto-switch profiles, the service reads the executable name of the
  foreground window. It is compared against your profile rules in memory and never stored or sent.
- **Diagnostics** are generated only when you ask and are shown/saved locally; they contain device
  names/IDs and settings, never personal files.
- **Plugins** cannot access the network, files or other plugins' data (see
  [plugins/permissions.md](plugins/permissions.md)).
