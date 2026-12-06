//! `embersync-ctl` — scriptable control of the running EmberSync service (also used for benchmarks).
//!
//! ```text
//! embersync-ctl state | devices | effects | frame | diag | stats [seconds]
//! embersync-ctl effect <effect-id> [key=json ...]     e.g. effect builtin:static color='"#ff0000"'
//! embersync-ctl brightness <0-100>
//! embersync-ctl profile <id>
//! embersync-ctl setting <device-id> <key> <json SettingValue>
//! embersync-ctl status <device-id> | identify <device-id> | resize <device-id> <zone> <leds>
//! embersync-ctl demo on|off | rescan | quit
//! ```

use embersync_core::effect::{EffectSpec, ParamValue};
use embersync_core::ipc::{Client, Request, Response};
use std::time::Duration;

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1)
}

fn call(c: &mut Client, r: Request) -> Response {
    match c.call(&r) {
        Ok(Response::Error { message }) => die(message),
        Ok(r) => r,
        Err(e) => die(e),
    }
}

fn state(c: &mut Client) -> Box<embersync_core::ipc::ServiceState> {
    match call(c, Request::GetState) {
        Response::State { state } => state,
        _ => die("unexpected response"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("state");
    let mut c = Client::connect(Duration::from_secs(3))
        .unwrap_or_else(|e| die(format!("service not reachable: {e}")));
    let arg = |i: usize| {
        args.get(i)
            .cloned()
            .unwrap_or_else(|| die(format!("missing argument {i}")))
    };
    match cmd {
        "state" => println!("{}", serde_json::to_string_pretty(&state(&mut c)).unwrap()),
        "devices" => {
            for d in state(&mut c).devices {
                println!(
                    "{}  [{}]  {:?}  leds={} fw={:?}",
                    d.display_name,
                    d.info.id,
                    d.info.support,
                    d.info.led_count(),
                    d.info.firmware
                );
                for (k, v) in &d.values {
                    println!("    {k} = {v:?}");
                }
                if let Some(e) = d.last_error {
                    println!("    last error: {e}");
                }
            }
        }
        "effects" => {
            if let Response::Effects { effects } = call(&mut c, Request::ListEffects) {
                for e in effects {
                    println!("{:<40} {} ({})", e.id, e.name, e.category);
                }
            }
        }
        "frame" => println!(
            "{}",
            serde_json::to_string(&call(&mut c, Request::GetFrame)).unwrap()
        ),
        "diag" => {
            if let Response::Diagnostics { report } = call(&mut c, Request::GetDiagnostics) {
                println!("{report}");
            }
        }
        "stats" => {
            let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
            for _ in 0..secs.max(1) {
                let s = state(&mut c).stats;
                println!(
                    "ws={:.1}MB private={:.1}MB animated={} fps={:.1} frame={}us writes/s={:.1} dedup={} inputs={:?}",
                    s.working_set_bytes as f64 / 1048576.0,
                    s.private_bytes as f64 / 1048576.0,
                    s.animated,
                    s.measured_fps,
                    s.frame_time_us,
                    s.device_writes_per_sec,
                    s.frames_deduplicated,
                    s.active_inputs
                );
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        "effect" => {
            let mut spec = EffectSpec::new(&arg(1));
            for kv in &args[2..] {
                let (k, v) = kv.split_once('=').unwrap_or_else(|| die("params are key=json"));
                let raw: serde_json::Value = serde_json::from_str(v).unwrap_or_else(|e| die(e));
                let pv = match raw {
                    serde_json::Value::Number(n) => ParamValue::Float(n.as_f64().unwrap_or(0.0) as f32),
                    serde_json::Value::Bool(b) => ParamValue::Bool(b),
                    serde_json::Value::String(s) if s.starts_with('#') => {
                        ParamValue::Color(s.parse().unwrap_or_else(|e| die(e)))
                    }
                    serde_json::Value::String(s) => ParamValue::Choice(s),
                    other => serde_json::from_value(other).unwrap_or_else(|e| die(e)),
                };
                spec.params.insert(k.into(), pv);
            }
            let mut lighting = state(&mut c).lighting;
            lighting.base = spec;
            call(&mut c, Request::SetLighting { lighting });
        }
        "brightness" => {
            call(
                &mut c,
                Request::SetBrightness {
                    brightness: arg(1).parse().unwrap_or_else(|e| die(e)),
                },
            );
        }
        "profile" => {
            call(&mut c, Request::ActivateProfile { id: arg(1) });
        }
        "setting" => {
            let value = serde_json::from_str(&arg(3)).unwrap_or_else(|e| die(e));
            call(
                &mut c,
                Request::SetDeviceSetting {
                    device: embersync_core::device::DeviceId(arg(1)),
                    key: arg(2),
                    value,
                },
            );
        }
        "status" => {
            call(
                &mut c,
                Request::RefreshDeviceStatus {
                    device: embersync_core::device::DeviceId(arg(1)),
                },
            );
        }
        "identify" => {
            call(
                &mut c,
                Request::Identify {
                    device: embersync_core::device::DeviceId(arg(1)),
                },
            );
        }
        "resize" => {
            call(
                &mut c,
                Request::ResizeZone {
                    device: embersync_core::device::DeviceId(arg(1)),
                    zone: arg(2),
                    leds: arg(3).parse().unwrap_or_else(|e| die(e)),
                },
            );
        }
        "demo" => {
            call(
                &mut c,
                Request::SetDemoDevices {
                    enabled: arg(1) == "on",
                },
            );
        }
        "rescan" => {
            call(&mut c, Request::Rescan);
        }
        "fan" => {
            // embersync-ctl fan CPUFAN bios | fixed <percent> | curve silent|balanced|performance
            use embersync_core::fans::{FanMode, Preset};
            let mode = match arg(2).as_str() {
                "bios" => FanMode::Bios,
                "fixed" => FanMode::Fixed {
                    percent: arg(3).parse().unwrap_or_else(|e| die(e)),
                },
                "curve" => {
                    let p = Preset::ALL
                        .into_iter()
                        .find(|p| p.label().eq_ignore_ascii_case(&arg(3)))
                        .unwrap_or_else(|| die("preset: silent, balanced or performance"));
                    FanMode::Curve { points: p.points() }
                }
                _ => die("usage: fan <CPUFAN|SYSFAN|AUXFAN0..4> bios | fixed <percent> | curve <preset>"),
            };
            call(&mut c, Request::SetFanMode { fan: arg(1), mode });
        }
        "sensors" => {
            let st = state(&mut c);
            match st.hw_sensors {
                Some(s) => {
                    for t in &s.temps {
                        println!("{:<12} {:>5.1} °C", t.name, t.celsius);
                    }
                    for f in &s.fans {
                        println!(
                            "{:<8} {:>5} rpm  duty {:>3}%  {}",
                            f.name,
                            f.rpm.map_or("-".into(), |r| r.to_string()),
                            f.duty.map_or("-".into(), |d| d.to_string()),
                            if f.controlled { "EmberSync" } else { "BIOS" }
                        );
                    }
                }
                None => println!("no sensor reading (helper not running or chip not supported)"),
            }
        }
        "plugins" => {
            for p in state(&mut c).plugins {
                println!(
                    "{} {}  enabled={} loaded={} granted={:?} error={:?}",
                    p.id, p.version, p.enabled, p.loaded, p.granted_permissions, p.error
                );
            }
        }
        "plugin-install" => {
            let bytes = std::fs::read(arg(1)).unwrap_or_else(|e| die(e));
            let v = embersync_plugin::package::validate_plugin_package(&bytes, embersync_core::APP_VERSION)
                .unwrap_or_else(|e| die(e));
            let src = embersync_plugin::install::InstallSource::Sideload { file_name: arg(1) };
            embersync_plugin::install::install(
                &embersync_core::paths::plugins_dir(),
                &v,
                src,
                embersync_core::APP_VERSION,
            )
            .unwrap_or_else(|e| die(e));
            call(&mut c, Request::ReloadPlugins);
            println!(
                "installed {} {} (new plugins start disabled; updates keep their settings)",
                v.manifest.id, v.manifest.version
            );
        }
        "plugin-enable" => {
            call(
                &mut c,
                Request::SetPluginPermissions {
                    id: arg(1),
                    granted: args[2..].to_vec(),
                },
            );
            call(
                &mut c,
                Request::SetPluginEnabled {
                    id: arg(1),
                    enabled: true,
                },
            );
        }
        "plugin-log" => {
            if let Response::Log { lines } = call(&mut c, Request::GetPluginLog { id: arg(1) }) {
                lines.iter().for_each(|l| println!("{l}"));
            }
        }
        "quit" => {
            call(&mut c, Request::Shutdown);
        }
        other => die(format!("unknown command '{other}'")),
    }
}
