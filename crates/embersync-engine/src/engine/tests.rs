use super::*;
use embersync_core::config::ServiceConfig;
use embersync_core::device::*;
use embersync_core::effect::{Assignment, LightingState, ParamValue};
use embersync_core::profile::Profile;
use embersync_core::settings::DpiStages;
use embersync_hw::HwError;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Test driver with observable output and injectable failures.
struct TestDev {
    info: DeviceInfo,
    key: String,
    writes: Arc<AtomicU64>,
    last: Arc<Mutex<Vec<Rgb>>>,
    unplugged: Arc<AtomicBool>,
    keepalive: Option<Duration>,
}

#[derive(Clone, Default)]
struct Probe {
    writes: Arc<AtomicU64>,
    last: Arc<Mutex<Vec<Rgb>>>,
    unplugged: Arc<AtomicBool>,
}

fn test_dev(id: &str, leds: u16, probe: &Probe) -> Box<dyn Driver> {
    Box::new(TestDev {
        info: DeviceInfo {
            id: DeviceId(id.into()),
            name: id.into(),
            vendor: "t".into(),
            kind: DeviceKind::LedStrip,
            driver: "test".into(),
            connection: Connection::Mock,
            support: SupportLevel::Simulated,
            firmware: None,
            zones: vec![
                Zone::linear("a", "A", leds / 2),
                Zone::linear("b", "B", leds - leds / 2),
            ],
            capabilities: Capabilities::default(),
            settings: vec![],
            notes: vec![],
        },
        key: format!("test:{id}"),
        writes: probe.writes.clone(),
        last: probe.last.clone(),
        unplugged: probe.unplugged.clone(),
        keepalive: None,
    })
}

impl Driver for TestDev {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn hw_key(&self) -> &str {
        &self.key
    }
    fn keepalive(&self) -> Option<Duration> {
        self.keepalive
    }
    fn set_colors(&mut self, colors: &[Rgb]) -> Result<(), HwError> {
        if self.unplugged.load(Ordering::Relaxed) {
            return Err(HwError::Transport(
                embersync_hw::transport::TransportError::Disconnected,
            ));
        }
        self.writes.fetch_add(1, Ordering::Relaxed);
        *self.last.lock().unwrap() = colors.to_vec();
        Ok(())
    }
}

fn solid(c: Rgb) -> LightingState {
    LightingState {
        base: EffectSpec::new("builtin:static").with("color", ParamValue::Color(c)),
        overrides: vec![],
        brightness: 100,
    }
}

fn engine_with(lighting: LightingState) -> Engine {
    let mut cfg = ServiceConfig::default();
    cfg.active_profile_mut().lighting = lighting;
    Engine::new(cfg, None, false)
}

#[test]
fn static_effect_renders_once_then_sleeps() {
    let mut e = engine_with(solid(Rgb::new(10, 20, 30)));
    let p = Probe::default();
    e.add_driver(test_dev("d1", 10, &p));
    e.rebuild();
    let now = Instant::now();
    let next = e.tick(now);
    e.flush_io();
    assert_eq!(p.writes.load(Ordering::Relaxed), 1);
    assert_eq!(next, None, "static content must not schedule wake-ups");
    for i in 1..50 {
        assert_eq!(e.tick(now + Duration::from_millis(i * 40)), None);
    }
    e.flush_io();
    assert_eq!(
        p.writes.load(Ordering::Relaxed),
        1,
        "identical frames must not be resent"
    );
    assert_eq!(p.last.lock().unwrap()[0], Rgb::new(10, 20, 30));
}

#[test]
fn animated_effect_schedules_frames_at_fps() {
    let mut cfg = ServiceConfig::default();
    cfg.render.max_fps = 25;
    cfg.active_profile_mut().lighting = LightingState::default(); // rainbow wave
    let mut e = Engine::new(cfg, None, false);
    let p = Probe::default();
    e.add_driver(test_dev("d1", 30, &p));
    e.rebuild();
    let t0 = Instant::now();
    let next = e.tick(t0).expect("animated effect needs a wake-up");
    e.flush_io();
    assert!(next <= Duration::from_millis(40), "{next:?}");
    let mut t = t0;
    for _ in 0..20 {
        t += Duration::from_millis(40);
        e.tick(t);
        e.flush_io();
    }
    assert!(p.writes.load(Ordering::Relaxed) >= 20);
}

#[test]
fn no_devices_means_no_work() {
    let mut e = engine_with(LightingState::default());
    assert_eq!(e.tick(Instant::now()), None);
}

#[test]
fn brightness_scales_output() {
    let mut l = solid(Rgb::new(200, 100, 50));
    l.brightness = 50;
    let mut e = engine_with(l);
    let p = Probe::default();
    e.add_driver(test_dev("d1", 2, &p));
    e.rebuild();
    e.tick(Instant::now());
    e.flush_io();
    assert_eq!(p.last.lock().unwrap()[0], Rgb::new(100, 50, 25));
    e.handle(Request::SetBrightness { brightness: 0 });
    e.tick(Instant::now());
    e.flush_io();
    assert_eq!(p.last.lock().unwrap()[0], Rgb::BLACK);
}

#[test]
fn zone_override_applies_only_to_that_zone() {
    let mut l = solid(Rgb::new(255, 0, 0));
    l.overrides.push(Assignment {
        target: Target::Zone {
            device: DeviceId("d1".into()),
            zone: "b".into(),
        },
        spec: EffectSpec::new("builtin:static").with("color", ParamValue::Color(Rgb::new(0, 0, 255))),
    });
    let mut e = engine_with(l);
    let p = Probe::default();
    e.add_driver(test_dev("d1", 4, &p));
    e.rebuild();
    e.tick(Instant::now());
    e.flush_io();
    let last = p.last.lock().unwrap().clone();
    assert_eq!(
        last,
        vec![
            Rgb::new(255, 0, 0),
            Rgb::new(255, 0, 0),
            Rgb::new(0, 0, 255),
            Rgb::new(0, 0, 255)
        ]
    );
}

#[test]
fn spatial_effect_is_synchronised_across_devices() {
    // Two devices placed on top of each other: same canvas X → same colour.
    let mut e = engine_with(LightingState {
        base: EffectSpec::new("builtin:rainbow_wave").with("direction", ParamValue::Choice("right".into())),
        overrides: vec![],
        brightness: 100,
    });
    let (p1, p2) = (Probe::default(), Probe::default());
    e.add_driver(test_dev("a", 8, &p1));
    e.add_driver(test_dev("b", 8, &p2));
    for id in ["a", "b"] {
        e.handle(Request::SetPlacement {
            device: DeviceId(id.into()),
            placement: Placement {
                x: 0.0,
                y: if id == "a" { 0.0 } else { 0.5 },
                w: 1.0,
                h: 0.2,
                rotation: 0,
            },
        });
    }
    e.tick(Instant::now());
    e.flush_io();
    // Zones stack vertically within a device but share X positions.
    assert_eq!(*p1.last.lock().unwrap(), *p2.last.lock().unwrap());
    let a = p1.last.lock().unwrap().clone();
    assert_ne!(a[0], a[3], "colour must vary along the wave direction");
}

#[test]
fn disconnected_device_is_removed_others_keep_working() {
    let mut cfg = ServiceConfig::default();
    cfg.active_profile_mut().lighting = LightingState::default();
    let mut e = Engine::new(cfg, None, false);
    let (good, bad) = (Probe::default(), Probe::default());
    e.add_driver(test_dev("good", 4, &good));
    e.add_driver(test_dev("bad", 4, &bad));
    e.rebuild();
    let mut t = Instant::now();
    e.tick(t);
    e.flush_io();
    bad.unplugged.store(true, Ordering::Relaxed);
    for _ in 0..5 {
        t += Duration::from_millis(40);
        e.tick(t);
        e.flush_io();
    }
    let st = e.state();
    assert_eq!(st.devices.len(), 1);
    assert_eq!(st.devices[0].info.id.as_str(), "good");
    let before = good.writes.load(Ordering::Relaxed);
    t += Duration::from_millis(40);
    e.tick(t);
    e.flush_io();
    assert!(good.writes.load(Ordering::Relaxed) > before);
}

#[test]
fn keepalive_resends_unchanged_frames() {
    let mut e = engine_with(solid(Rgb::WHITE));
    let p = Probe::default();
    let mut d = test_dev("k", 3, &p);
    // Downcast-free: build a keepalive device directly.
    let mut td = TestDev {
        info: d.info().clone(),
        key: "k2".into(),
        writes: p.writes.clone(),
        last: p.last.clone(),
        unplugged: p.unplugged.clone(),
        keepalive: Some(Duration::from_secs(1)),
    };
    td.info.id = DeviceId("k2".into());
    d = Box::new(td);
    e.add_driver(d);
    e.rebuild();
    let t0 = Instant::now();
    let next = e.tick(t0).expect("keepalive needs wake-up");
    e.flush_io();
    assert!(next <= Duration::from_secs(1));
    assert_eq!(p.writes.load(Ordering::Relaxed), 1);
    e.tick(t0 + Duration::from_millis(1100));
    e.flush_io();
    assert_eq!(p.writes.load(Ordering::Relaxed), 2);
}

#[test]
fn device_settings_are_validated_and_stored_in_profile() {
    let mut cfg = ServiceConfig::default();
    cfg.demo_devices = true;
    let mut e = Engine::new(cfg, None, false);
    let mouse = DeviceId("mock:mouse".into());
    let ok = SettingValue::DpiStages(DpiStages {
        stages: vec![800, 1600],
        active: 0,
    });
    assert_eq!(
        e.handle(Request::SetDeviceSetting {
            device: mouse.clone(),
            key: keys::DPI_STAGES.into(),
            value: ok.clone()
        }),
        Response::Ok
    );
    let bad = SettingValue::DpiStages(DpiStages {
        stages: vec![99_999],
        active: 0,
    });
    assert!(matches!(
        e.handle(Request::SetDeviceSetting {
            device: mouse.clone(),
            key: keys::DPI_STAGES.into(),
            value: bad
        }),
        Response::Error { .. }
    ));
    let cfg = e.take_dirty_config().expect("dirty");
    assert_eq!(cfg.active_profile().device_settings[&mouse][keys::DPI_STAGES], ok);
}

#[test]
fn foreground_app_switches_profile_and_restores() {
    let mut cfg = ServiceConfig::default();
    let mut fps = Profile::new("fps", "FPS", solid(Rgb::new(255, 0, 0)));
    fps.auto_activate_for = vec!["cs2.exe".into()];
    cfg.profiles.push(fps);
    cfg.active_profile = "work".into();
    let mut e = Engine::new(cfg, None, false);
    e.foreground_app("CS2.EXE");
    assert_eq!(e.active_profile_id(), "fps");
    e.foreground_app("explorer.exe");
    assert_eq!(e.active_profile_id(), "work");
}

#[test]
fn missing_plugin_effect_falls_back_with_warning() {
    let mut e = engine_with(LightingState {
        base: EffectSpec::new("plugin:gone/fx"),
        overrides: vec![],
        brightness: 100,
    });
    let p = Probe::default();
    e.add_driver(test_dev("d", 2, &p));
    e.rebuild();
    e.tick(Instant::now());
    e.flush_io();
    assert!(e.state().warnings.iter().any(|w| w.contains("plugin:gone/fx")));
    assert_eq!(p.writes.load(Ordering::Relaxed), 1);
}

#[test]
fn disabled_device_receives_nothing() {
    let mut e = engine_with(solid(Rgb::WHITE));
    let p = Probe::default();
    e.add_driver(test_dev("d", 2, &p));
    e.handle(Request::SetDeviceEnabled {
        device: DeviceId("d".into()),
        enabled: false,
    });
    e.tick(Instant::now());
    e.flush_io();
    assert_eq!(p.writes.load(Ordering::Relaxed), 0);
}

#[test]
fn every_request_is_handled_without_panicking() {
    let mut cfg = ServiceConfig::default();
    cfg.demo_devices = true;
    let mut e = Engine::new(cfg, None, false);
    let dev = DeviceId("mock:strip".into());
    let reqs = vec![
        Request::GetState,
        Request::GetFrame,
        Request::ListEffects,
        Request::ResizeZone {
            device: dev.clone(),
            zone: "strip".into(),
            leds: 120,
        },
        Request::ResizeZone {
            device: dev.clone(),
            zone: "strip".into(),
            leds: 9999,
        },
        Request::Identify { device: dev.clone() },
        Request::RenameDevice {
            device: dev.clone(),
            name: "  Desk strip ".into(),
        },
        Request::ActivateProfile { id: "nope".into() },
        Request::DeleteProfile { id: "music".into() },
        Request::SetDeviceSetting {
            device: DeviceId("ghost".into()),
            key: "x".into(),
            value: SettingValue::Bool(true),
        },
        Request::GetDiagnostics,
        Request::Rescan,
    ];
    for r in reqs {
        let _ = e.handle(r);
        e.tick(Instant::now());
        e.flush_io();
    }
    let st = e.state();
    assert_eq!(
        st.devices.iter().find(|d| d.info.id == dev).unwrap().display_name,
        "Desk strip"
    );
}

fn wave() -> LightingState {
    LightingState {
        base: EffectSpec::new("builtin:wave"),
        overrides: vec![],
        brightness: 100,
    }
}

#[test]
fn pause_freezes_the_frame_and_stops_scheduling() {
    let mut e = engine_with(wave());
    let probe = Probe::default();
    e.add_driver(test_dev("d", 20, &probe));
    let t0 = Instant::now();
    e.tick(t0);
    e.flush_io();
    let pb = embersync_core::config::Playback {
        paused: true,
        ..Default::default()
    };
    e.handle(Request::SetPlayback { playback: pb });
    e.tick(t0 + Duration::from_millis(40));
    e.flush_io();
    let frozen = probe.last.lock().unwrap().clone();
    // Long after: no periodic frames are scheduled and the output doesn't change.
    assert!(
        e.tick(t0 + Duration::from_secs(3)).is_none(),
        "paused effect needs no wake-ups"
    );
    e.flush_io();
    assert_eq!(*probe.last.lock().unwrap(), frozen);
    assert!(e.state().playback.paused);
}

#[test]
fn step_effect_cycles_favourites_then_all() {
    let mut e = engine_with(wave());
    let pb = embersync_core::config::Playback {
        favorites: vec![
            "builtin:static".into(),
            "builtin:wave".into(),
            "plugin:not/installed".into(),
        ],
        ..Default::default()
    };
    e.handle(Request::SetPlayback { playback: pb });
    e.handle(Request::StepEffect { direction: 1 });
    assert_eq!(
        e.state().lighting.base.effect,
        "builtin:static",
        "wraps around the installed favourites"
    );
    e.handle(Request::StepEffect { direction: -1 });
    assert_eq!(e.state().lighting.base.effect, "builtin:wave");
    // No favourites: every input-free effect, never one that captures the screen or audio.
    e.handle(Request::SetPlayback {
        playback: Default::default(),
    });
    let descs = e.effect_descriptors();
    for _ in 0..descs.len() + 2 {
        e.handle(Request::StepEffect { direction: 0 });
        let id = e.state().lighting.base.effect;
        let d = descs.iter().find(|d| d.id == id).unwrap();
        assert!(d.inputs.is_empty(), "{id} needs an input");
    }
}

#[test]
fn rotation_switches_effect_on_schedule() {
    let mut e = engine_with(wave());
    let probe = Probe::default();
    e.add_driver(test_dev("d", 10, &probe));
    let pb = embersync_core::config::Playback {
        rotate_minutes: 1,
        ..Default::default()
    };
    e.handle(Request::SetPlayback { playback: pb });
    let start = Instant::now();
    let wait = e.tick(start).unwrap();
    assert!(wait <= Duration::from_secs(60));
    e.tick(start + Duration::from_secs(30));
    assert_eq!(e.state().lighting.base.effect, "builtin:wave");
    e.tick(start + Duration::from_secs(61));
    assert_ne!(
        e.state().lighting.base.effect,
        "builtin:wave",
        "rotated after a minute"
    );
}
