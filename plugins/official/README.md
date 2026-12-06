# Official plugins

Effects made by Domin Studio. Each is a normal plugin built with the public SDK, so they also
serve as worked examples. All are sandboxed WebAssembly and are packaged and validated on every CI run.

| Plugin | Category | Permissions | What it does | Cost* |
|---|---|---|---|---|
| Plasma | Ambient | – | Interfering colour waves (palette, speed, scale) | 0.17 ms |
| Lava Lamp | Ambient | – | Soft blobs that drift, merge and split | 0.10 ms |
| Ocean | Ambient | – | Underwater caustics over a deep-water gradient | 0.38 ms |
| Candlelight | Ambient | – | Warm, gently flickering flame light | 0.20 ms |
| Lightning Storm | Ambient | – | Cloudy sky lit by sudden, flickering strikes | 0.21 ms |
| Meteor Shower | Motion | – | Bright heads with fading tails | 0.22 ms |
| Matrix Rain | Motion | – | Falling code streams | 0.07 ms |
| Vortex | Motion | – | Spiral arms rotating around the centre | 0.17 ms |
| Fireworks | Motion | – | Bursts that bloom, sag and fade | 0.10 ms |
| Heartbeat | Pulse | – | Lub-dub pulse radiating from the centre | 0.18 ms |
| Police Lights | Alert | – | Alternating red/blue double flashes | 0.01 ms |
| Beat Ripple | Audio | `audio.read` | A ring of colour on every bass hit | 0.01 ms† |
| System Monitor | System | `sensors.read` | CPU and memory load as bars | 0.05 ms |
| Screen Mood | Screen | `screen.read` | Lighting follows your screen colours | 0.01 ms† |

\* Render time per frame for 300 LEDs inside the sandbox (`bench_plugins`, release build, dev PC).
At 30 fps the budget is 33 ms, so even Ocean uses about 1 % of one CPU core.
† Measured without the permission granted (idle path); with live input the cost depends on the input.

Plugins that need a permission show a calm idle animation when it isn't granted, so it's obvious
they're waiting rather than broken.

## Build, test and package

```sh
cd plugins
cargo test --workspace --target x86_64-pc-windows-msvc   # native unit tests
cargo build --release                                    # WebAssembly
ember-dev pack official/plasma -o plasma.emberplugin
ember-dev validate plasma.emberplugin
```
