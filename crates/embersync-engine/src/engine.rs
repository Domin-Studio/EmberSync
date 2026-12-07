//! The render scheduler and device manager. Single-threaded by design: the service runs one engine
//! thread; drivers are owned here so there is no locking on the hot path.
//!
//! Scheduling rules:
//! - Static content (e.g. a solid colour) is rendered **once**; afterwards `tick` returns `None` and
//!   the engine thread sleeps until a request or hot-plug event arrives.
//! - A device only receives a frame when its colours actually changed (dedup), or when its driver
//!   declares a keep-alive interval.
//! - One failing device is paused/removed without affecting the others.

use crate::devices::DeviceHandle;
use crate::effects::{BuiltinFactory, Effect, EffectFactory, RenderCtx};
use crate::inputs::{InputFrame, InputManager};
use crate::plugins::PluginHost;
use embersync_core::Rgb;
use embersync_core::config::ServiceConfig;
use embersync_core::device::DeviceId;
use embersync_core::effect::{EffectDescriptor, EffectSpec, InputSource, Target};
use embersync_core::ipc::*;
use embersync_core::layout::Placement;
use embersync_core::settings::{SettingKind, SettingValue, keys};
use embersync_hw::Driver;
use embersync_hw::discovery::Discovery;
use embersync_hw::drivers::ddp::DdpDevice;
use embersync_hw::drivers::mock::{MockDevice, MockProbe};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

const STATUS_INTERVAL: Duration = Duration::from_secs(300);
const IDENTIFY_FOR: Duration = Duration::from_millis(2500);
/// Windows sleeps round up to the next ~15.6 ms timer tick. Waking slightly early and treating a
/// frame as due within this slack keeps the real frame rate at the target without raising the
/// system timer resolution (which would cost battery/CPU system-wide).
const FRAME_SLACK: Duration = Duration::from_millis(8);

struct Slot {
    /// The driver runs on its own I/O worker; see [`crate::devices`].
    driver: DeviceHandle,
    range: Range<usize>,
    last_sent: Vec<Rgb>,
    last_write: Option<Instant>,
    values: BTreeMap<String, SettingValue>,
    /// Last settings/status error (frame errors are tracked by the worker).
    last_error: Option<String>,
    next_status: Instant,
    identify_until: Option<Instant>,
}

struct Layer {
    range: Range<usize>,
    effect: Box<dyn Effect>,
}

#[derive(Default)]
struct Meter {
    window_start: Option<Instant>,
    frames: u32,
    writes: u32,
    busy: Duration,
    fps: f32,
    writes_per_sec: f32,
    frame_us: u32,
    dedup: u64,
}

pub struct Engine {
    cfg: ServiceConfig,
    cfg_dirty: bool,
    builtins: BuiltinFactory,
    plugins: Option<Box<dyn PluginHost>>,
    slots: Vec<Slot>,
    positions: Vec<[f32; 2]>,
    frame: Vec<Rgb>,
    layers: Vec<Layer>,
    animated: bool,
    needs_render: bool,
    effect_start: Instant,
    /// Effect time frozen at this value while playback is paused.
    paused_t: Option<f32>,
    /// When the effect last changed by rotation or next/previous (rotation timer base).
    last_rotate: Instant,
    last_frame: Option<Instant>,
    inputs: InputManager,
    input_frame: InputFrame,
    discovery: Discovery,
    hid_enabled: bool,
    demo_probe: MockProbe,
    meter: Meter,
    started: Instant,
    warnings: Vec<String>,
    /// Profile chosen by the user, restored when an auto-activated app leaves the foreground.
    manual_profile: Option<String>,
    locked: bool,
    /// Process memory reporter `(working set, private bytes)`, set by the service.
    pub memory_probe: Option<fn() -> (u64, u64)>,
}

impl Engine {
    /// `hid_enabled = false` gives a hardware-free engine (tests, benchmarks).
    pub fn new(mut cfg: ServiceConfig, mut plugins: Option<Box<dyn PluginHost>>, hid_enabled: bool) -> Self {
        let warnings: Vec<String> = cfg
            .validate()
            .into_iter()
            .map(|f| format!("Config repaired: {f}"))
            .collect();
        if let Some(p) = plugins.as_mut() {
            p.reload(&cfg.plugins);
        }
        let now = Instant::now();
        let mut e = Self {
            cfg,
            cfg_dirty: false,
            builtins: BuiltinFactory::default(),
            plugins,
            slots: Vec::new(),
            positions: Vec::new(),
            frame: Vec::new(),
            layers: Vec::new(),
            animated: false,
            needs_render: true,
            effect_start: now,
            paused_t: None,
            last_rotate: now,
            last_frame: None,
            inputs: InputManager::default(),
            input_frame: InputFrame::default(),
            discovery: Discovery::new(),
            hid_enabled,
            demo_probe: MockProbe::default(),
            meter: Meter::default(),
            started: now,
            warnings,
            manual_profile: None,
            locked: false,
            memory_probe: None,
        };
        e.sync_virtual_devices();
        e.rebuild();
        e
    }

    pub fn demo_probe(&self) -> &MockProbe {
        &self.demo_probe
    }

    pub fn is_animated(&self) -> bool {
        self.animated
    }

    // ---------------------------------------------------------------- devices

    /// Hot-plug scan. Called at startup and on Windows device-change notifications.
    pub fn scan(&mut self) {
        if !self.hid_enabled {
            return;
        }
        let open: HashSet<String> = self.slots.iter().map(|s| s.driver.hw_key().to_string()).collect();
        let sizes = self.cfg.zone_sizes.clone();
        let lookup = move |id: &DeviceId, zone: &str| sizes.get(id).and_then(|m| m.get(zone)).copied();
        let res = self.discovery.scan(&open, &lookup);
        for e in &res.errors {
            tracing::warn!("{e}");
        }
        let before = self.slots.len();
        self.slots.retain(|s| {
            let k = s.driver.hw_key();
            let keep = !k.starts_with(r"\\?\") || res.present_keys.contains(k);
            if !keep {
                tracing::info!(device = %s.driver.info().name, "device removed");
            }
            keep
        });
        let mut changed = before != self.slots.len() || !res.opened.is_empty();
        for d in res.opened {
            self.add_driver(d);
        }
        changed |= self.scan_ram();
        if changed {
            self.rebuild();
        }
    }

    /// RAM sticks via the elevated SMBus helper, when the user enabled RAM lighting.
    fn scan_ram(&mut self) -> bool {
        if !self.cfg.ram_lighting || self.slots.iter().any(|s| s.driver.hw_key().starts_with("smbus:")) {
            return false;
        }
        let Some((conn, sticks)) = embersync_hw::drivers::smbus_proxy::connect() else {
            return false;
        };
        for (slot, stick) in sticks.iter().enumerate() {
            let d = embersync_hw::drivers::smbus_proxy::RamStick::new(conn.clone(), stick, slot);
            self.add_driver(Box::new(d));
        }
        !sticks.is_empty()
    }

    pub fn add_driver(&mut self, mut driver: Box<dyn Driver>) {
        if let Some(sizes) = self.cfg.zone_sizes.get(&driver.info().id).cloned() {
            for (zone, n) in sizes {
                let _ = driver.resize_zone(&zone, n);
            }
        }
        let info = driver.info().clone();
        if !self.cfg.layout.placements.contains_key(&info.id) {
            self.cfg.layout.placement_or_default(&info);
            self.cfg_dirty = true;
        }
        let mut slot = Slot {
            driver: DeviceHandle::spawn(driver),
            range: 0..0,
            last_sent: Vec::new(),
            last_write: None,
            values: BTreeMap::new(),
            last_error: None,
            next_status: Instant::now(),
            identify_until: None,
        };
        // Apply only settings the user explicitly chose in the active profile.
        if let Some(settings) = self.cfg.active_profile().device_settings.get(&info.id).cloned() {
            apply_settings(&mut slot, &settings);
        }
        refresh_status(&mut slot);
        self.slots.push(slot);
        self.slots
            .sort_by(|a, b| a.driver.info().id.cmp(&b.driver.info().id));
        self.needs_render = true;
    }

    /// Open/close demo and network devices to match the config.
    fn sync_virtual_devices(&mut self) {
        self.slots.retain(|s| {
            let id = s.driver.info().id.as_str();
            !(id.starts_with("mock:") || id.starts_with("ddp:"))
        });
        if self.cfg.demo_devices {
            for d in MockDevice::demo_set(&self.demo_probe) {
                self.add_driver(d);
            }
        }
        for n in self.cfg.network_devices.clone() {
            match DdpDevice::open(&n.name, &n.address, n.led_count) {
                Ok(d) => self.add_driver(Box::new(d)),
                Err(e) => self.warnings.push(format!("Network device '{}': {e}", n.name)),
            }
        }
    }

    // ---------------------------------------------------------------- effects / layout

    fn factory_create(&self, spec: &EffectSpec) -> Option<Box<dyn Effect>> {
        if spec.effect.starts_with("plugin:") {
            self.plugins.as_ref().and_then(|p| p.create(spec))
        } else {
            self.builtins.create(spec)
        }
    }

    pub fn effect_descriptors(&self) -> Vec<EffectDescriptor> {
        let mut v = self.builtins.descriptors();
        if let Some(p) = &self.plugins {
            v.extend(p.descriptors());
        }
        v
    }

    /// Recompute LED positions and effect layers after any device/layout/effect change.
    /// Hand the fan settings to the hardware monitor thread (which forwards them to the helper).
    pub fn push_fans(&self) {
        crate::hwmon::set_fans(
            self.cfg
                .fans
                .iter()
                .map(|(fan, mode)| embersync_core::fans::FanSetting {
                    fan: fan.clone(),
                    mode: mode.clone(),
                })
                .collect(),
        );
    }

    fn rebuild(&mut self) {
        embersync_hw::drivers::smbus_proxy::set_ram_fps(self.cfg.render.ram_fps);
        self.positions.clear();
        let mut local = Vec::new();
        for s in &mut self.slots {
            let info = s.driver.info();
            let start = self.positions.len();
            if !self.cfg.disabled_devices.contains(&info.id) {
                let placement = self
                    .cfg
                    .layout
                    .placements
                    .get(&info.id)
                    .copied()
                    .map(Placement::sanitized)
                    .unwrap_or(Placement {
                        x: 0.05,
                        y: 0.05,
                        w: 0.9,
                        h: 0.1,
                        rotation: 0,
                    });
                local.clear();
                info.local_positions(&mut local);
                self.positions.extend(local.iter().map(|p| placement.map(*p)));
            }
            s.range = start..self.positions.len();
            if s.last_sent.len() != s.range.len() {
                s.last_sent.clear(); // force resend
            }
        }
        self.frame.clear();
        self.frame.resize(self.positions.len(), Rgb::BLACK);

        let lighting = self.cfg.active_profile().lighting.clone();
        self.layers.clear();
        let base = match self.factory_create(&lighting.base) {
            Some(e) => Some(e),
            None => {
                let w = format!(
                    "Effect '{}' is unavailable (plugin disabled or removed); showing a static colour.",
                    lighting.base.effect
                );
                if !self.warnings.contains(&w) {
                    self.warnings.push(w);
                }
                self.builtins.create(&EffectSpec::new("builtin:static"))
            }
        };
        if let Some(effect) = base {
            self.layers.push(Layer {
                range: 0..self.positions.len(),
                effect,
            });
        }
        for a in &lighting.overrides {
            let Some(range) = self.target_range(&a.target) else {
                continue;
            };
            if let Some(effect) = self.factory_create(&a.spec) {
                self.layers.push(Layer { range, effect });
            }
        }
        self.animated = self.layers.iter().any(|l| l.effect.animated());
        let mut needs: HashSet<InputSource> = HashSet::new();
        let descs = self.effect_descriptors();
        for spec in std::iter::once(&lighting.base).chain(lighting.overrides.iter().map(|o| &o.spec)) {
            if let Some(d) = descs.iter().find(|d| d.id == spec.effect) {
                needs.extend(d.inputs.iter().copied());
            }
        }
        if self.positions.is_empty() || self.locked {
            needs.clear(); // nothing to light: capture nothing
        }
        self.inputs.set_demand(&needs);
        self.effect_start = Instant::now();
        self.paused_t = self.cfg.playback.paused.then_some(0.0);
        self.needs_render = true;
    }

    fn target_range(&self, t: &Target) -> Option<Range<usize>> {
        let (dev, zone) = match t {
            Target::Device { device } => (device, None),
            Target::Zone { device, zone } => (device, Some(zone.as_str())),
        };
        let s = self.slots.iter().find(|s| &s.driver.info().id == dev)?;
        if s.range.is_empty() {
            return None;
        }
        match zone {
            None => Some(s.range.clone()),
            Some(z) => {
                let (off, n) = s.driver.info().zone_offset(z)?;
                Some(s.range.start + off..s.range.start + off + n)
            }
        }
    }

    // ---------------------------------------------------------------- scheduling

    /// Do any due work and return how long the caller may sleep (`None` = until the next event).
    pub fn tick(&mut self, now: Instant) -> Option<Duration> {
        let frame_interval = Duration::from_secs_f32(1.0 / self.cfg.render.max_fps.max(1) as f32);
        let identifying = self.slots.iter().any(|s| s.identify_until.is_some());
        let periodic = ((self.animated && self.paused_t.is_none()) || identifying) && !self.locked;
        let due = self.needs_render
            || (periodic
                && self
                    .last_frame
                    .is_none_or(|l| now.duration_since(l) + FRAME_SLACK >= frame_interval));
        if due {
            if self.positions.is_empty() {
                self.needs_render = false;
            } else {
                self.render_and_send(now);
            }
        }
        // Effect rotation (works with the UI closed).
        let rotate_every = (self.cfg.playback.rotate_minutes > 0 && !self.cfg.playback.paused)
            .then(|| Duration::from_secs(self.cfg.playback.rotate_minutes as u64 * 60));
        if let Some(every) = rotate_every
            && now.duration_since(self.last_rotate) >= every
        {
            self.step_effect(1);
        }
        self.keepalives(now);
        self.status_refresh(now);

        let mut next: Option<Duration> = None;
        let mut consider = |d: Duration| next = Some(next.map_or(d, |n: Duration| n.min(d)));
        if let Some(every) = rotate_every {
            consider(every.saturating_sub(now.duration_since(self.last_rotate)));
        }
        if periodic && !self.positions.is_empty() {
            let since = self.last_frame.map_or(Duration::ZERO, |l| now.duration_since(l));
            consider(frame_interval.saturating_sub(since).saturating_sub(FRAME_SLACK));
        }
        for s in &self.slots {
            if let (Some(k), Some(w)) = (s.driver.keepalive(), s.last_write) {
                consider(k.saturating_sub(now.duration_since(w)));
            }
            if s.driver.info().capabilities.battery {
                consider(s.next_status.saturating_duration_since(now));
            }
        }
        next
    }

    /// Switch effect: `1` next, `-1` previous, `0` random. Cycles through the favourites if any are
    /// installed, otherwise through every effect that needs no input (no surprise screen capture).
    /// With shuffle on, "next" is random too.
    pub fn step_effect(&mut self, direction: i8) {
        let descs = self.effect_descriptors();
        let known = |id: &String| descs.iter().any(|d| &d.id == id);
        let favs: Vec<String> = self
            .cfg
            .playback
            .favorites
            .iter()
            .filter(|f| known(f))
            .cloned()
            .collect();
        let pool: Vec<String> = if favs.is_empty() {
            descs
                .iter()
                .filter(|d| d.inputs.is_empty() && d.id != "builtin:off")
                .map(|d| d.id.clone())
                .collect()
        } else {
            favs
        };
        let n = pool.len();
        if n == 0 {
            return;
        }
        let cur = self.cfg.active_profile().lighting.base.effect.clone();
        let pos = pool.iter().position(|id| *id == cur);
        let random = direction == 0 || (direction > 0 && self.cfg.playback.shuffle);
        let idx = if random && n > 1 {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(7, |d| d.subsec_nanos() as usize);
            let r = seed % (n - 1);
            match pos {
                Some(p) if r >= p => r + 1,
                _ => r,
            }
        } else if direction >= 0 {
            pos.map_or(0, |p| (p + 1) % n)
        } else {
            pos.map_or(n - 1, |p| (p + n - 1) % n)
        };
        let mut lighting = self.cfg.active_profile().lighting.clone();
        lighting.base = embersync_core::effect::EffectSpec::new(&pool[idx]);
        self.cfg.active_profile_mut().lighting = lighting;
        self.cfg_dirty = true;
        self.last_rotate = Instant::now();
        self.rebuild();
    }

    /// Drop devices whose worker reported a disconnect.
    fn reap_gone(&mut self) {
        let before = self.slots.len();
        self.slots.retain(|s| !s.driver.is_gone());
        if self.slots.len() != before {
            self.rebuild();
        }
    }

    /// Block until every device worker has written its pending frame (tests/benchmarks).
    pub fn flush_io(&mut self) {
        for s in &self.slots {
            s.driver.wait_idle(Duration::from_secs(2));
        }
        self.reap_gone();
    }

    fn render_and_send(&mut self, now: Instant) {
        let t0 = Instant::now();
        let dt = self
            .last_frame
            .map_or(0.0, |l| now.duration_since(l).as_secs_f32())
            .min(0.25);
        self.last_frame = Some(now);
        self.needs_render = false;
        self.inputs.snapshot(&mut self.input_frame);
        let t = self
            .paused_t
            .unwrap_or_else(|| now.duration_since(self.effect_start).as_secs_f32());
        for layer in &mut self.layers {
            let r = layer.range.clone();
            if r.end > self.frame.len() {
                continue;
            }
            let ctx = RenderCtx {
                t,
                dt,
                positions: &self.positions[r.clone()],
                inputs: &self.input_frame,
            };
            let frame = &mut self.frame[r];
            // A buggy effect must not take the service down: catch and blank the layer.
            let res =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layer.effect.render(&ctx, frame)));
            if res.is_err() {
                frame.fill(Rgb::BLACK);
            }
        }
        let brightness = if self.locked {
            0
        } else {
            self.cfg.active_profile().lighting.brightness
        };
        if brightness < 100 {
            let b = (brightness as u32 * 255 / 100) as u8;
            self.frame.iter_mut().for_each(|c| *c = c.scale_u8(b));
        }
        self.reap_gone();
        for s in &mut self.slots {
            if s.range.is_empty() {
                continue;
            }
            if s.identify_until.is_some_and(|u| u <= now) {
                s.identify_until = None;
            }
            let slice = &mut self.frame[s.range.clone()];
            if s.identify_until.is_some() {
                let on = (now.duration_since(self.started).as_millis() / 250).is_multiple_of(2);
                slice.fill(if on { Rgb::WHITE } else { Rgb::BLACK });
            }
            if s.last_sent.as_slice() == &*slice {
                self.meter.dedup += 1;
                continue;
            }
            send(s, slice, now, &mut self.meter);
        }
        self.meter.frames += 1;
        self.meter.busy += t0.elapsed();
        let ws = *self.meter.window_start.get_or_insert(now);
        let el = now.duration_since(ws);
        if el >= Duration::from_secs(1) {
            let secs = el.as_secs_f32();
            self.meter.fps = self.meter.frames as f32 / secs;
            self.meter.writes_per_sec = self.meter.writes as f32 / secs;
            self.meter.frame_us = (self.meter.busy.as_micros() / self.meter.frames.max(1) as u128) as u32;
            self.meter.frames = 0;
            self.meter.writes = 0;
            self.meter.busy = Duration::ZERO;
            self.meter.window_start = Some(now);
        }
    }

    fn keepalives(&mut self, now: Instant) {
        for s in &mut self.slots {
            let (Some(k), Some(w)) = (s.driver.keepalive(), s.last_write) else {
                continue;
            };
            if now.duration_since(w) >= k && !s.last_sent.is_empty() {
                s.driver.submit(&s.last_sent);
                s.last_write = Some(now);
                self.meter.writes += 1;
            }
        }
    }

    fn status_refresh(&mut self, now: Instant) {
        for s in &mut self.slots {
            if s.driver.info().capabilities.battery && s.next_status <= now {
                refresh_status(s);
            }
        }
    }

    // ---------------------------------------------------------------- public state

    /// Workstation lock state (from the service's session notifications).
    pub fn set_locked(&mut self, locked: bool) {
        let effective = locked && self.cfg.render.off_when_locked;
        if self.locked != effective {
            self.locked = effective;
            self.rebuild();
        }
    }

    /// Foreground application changed (exe file name). Switches to a profile that lists it, and back
    /// to the user's manual choice once no listed app is in front.
    pub fn foreground_app(&mut self, exe: &str) {
        let hit = self
            .cfg
            .profiles
            .iter()
            .find(|p| p.auto_activate_for.iter().any(|a| a.eq_ignore_ascii_case(exe)))
            .map(|p| p.id.clone());
        match hit {
            Some(id) if id != self.cfg.active_profile => {
                if self.manual_profile.is_none() {
                    self.manual_profile = Some(self.cfg.active_profile.clone());
                }
                tracing::info!(%exe, profile = %id, "auto-activating profile");
                self.activate_profile(&id, false);
            }
            None => {
                if let Some(m) = self.manual_profile.take() {
                    self.activate_profile(&m, false);
                }
            }
            _ => {}
        }
    }

    pub fn active_profile_id(&self) -> &str {
        &self.cfg.active_profile
    }

    fn activate_profile(&mut self, id: &str, by_user: bool) -> bool {
        if !self.cfg.profiles.iter().any(|p| p.id == id) {
            return false;
        }
        self.cfg.active_profile = id.to_string();
        if by_user {
            self.cfg_dirty = true;
            self.manual_profile = None;
        }
        let settings = self.cfg.active_profile().device_settings.clone();
        for s in &mut self.slots {
            if let Some(v) = settings.get(&s.driver.info().id) {
                apply_settings(s, v);
            }
        }
        self.rebuild();
        true
    }

    /// Returns a config snapshot to persist if anything changed since the last call.
    pub fn take_dirty_config(&mut self) -> Option<ServiceConfig> {
        if self.cfg_dirty {
            self.cfg_dirty = false;
            Some(self.cfg.clone())
        } else {
            None
        }
    }

    /// Stop inputs and device workers (each worker flushes its last frame, then calls the driver's
    /// `shutdown`).
    pub fn shutdown(&mut self) {
        self.inputs.set_demand(&HashSet::new());
        self.slots.clear();
    }

    pub fn state(&self) -> ServiceState {
        let (ws, pb) = self.memory_probe.map_or((0, 0), |f| f());
        let settings = &self.cfg.plugins;
        ServiceState {
            service_version: embersync_core::APP_VERSION.into(),
            devices: self
                .slots
                .iter()
                .map(|s| {
                    let info = s.driver.info().clone();
                    DeviceEntry {
                        display_name: self
                            .cfg
                            .device_names
                            .get(&info.id)
                            .cloned()
                            .unwrap_or_else(|| info.name.clone()),
                        enabled: !self.cfg.disabled_devices.contains(&info.id),
                        connected: !s.driver.is_gone(),
                        placement: self
                            .cfg
                            .layout
                            .placements
                            .get(&info.id)
                            .copied()
                            .unwrap_or(Placement {
                                x: 0.05,
                                y: 0.05,
                                w: 0.9,
                                h: 0.1,
                                rotation: 0,
                            }),
                        values: s.values.clone(),
                        last_error: s.driver.last_error().or_else(|| s.last_error.clone()),
                        write_us: s.driver.write_us(),
                        writes: s.driver.writes(),
                        info,
                    }
                })
                .collect(),
            profiles: self.cfg.profiles.clone(),
            active_profile: self.cfg.active_profile.clone(),
            lighting: self.cfg.active_profile().lighting.clone(),
            network_devices: self.cfg.network_devices.clone(),
            openrgb: self.cfg.openrgb.clone(),
            render: self.cfg.render.clone(),
            demo_devices: self.cfg.demo_devices,
            ram_lighting: self.cfg.ram_lighting,
            developer_mode: settings.developer_mode,
            plugins: self
                .plugins
                .as_ref()
                .map(|p| p.summaries(settings))
                .unwrap_or_default(),
            stats: EngineStats {
                // Paused or static: nothing renders, so report 0 rather than the last measurement.
                animated: self.animated && self.paused_t.is_none(),
                target_fps: self.cfg.render.max_fps,
                measured_fps: if self.animated && self.paused_t.is_none() {
                    self.meter.fps
                } else {
                    0.0
                },
                frame_time_us: self.meter.frame_us,
                device_writes_per_sec: if self.animated && self.paused_t.is_none() {
                    self.meter.writes_per_sec
                } else {
                    0.0
                },
                frames_deduplicated: self.meter.dedup,
                working_set_bytes: ws,
                private_bytes: pb,
                uptime_secs: self.started.elapsed().as_secs(),
                active_inputs: self.inputs.active(),
            },
            warnings: self.warnings.clone(),
            hw_sensors: crate::hwmon::latest(),
            fan_modes: self.cfg.fans.clone(),
            playback: self.cfg.playback.clone(),
        }
    }

    fn snapshot(&self) -> FrameSnapshot {
        FrameSnapshot {
            devices: self
                .slots
                .iter()
                .filter(|s| !s.range.is_empty())
                .map(|s| DeviceFrame {
                    device: s.driver.info().id.clone(),
                    positions: self.positions[s.range.clone()]
                        .iter()
                        .map(|p| [(p[0] * 1000.0) as u16, (p[1] * 1000.0) as u16])
                        .collect(),
                    colors: self.frame[s.range.clone()].to_vec(),
                })
                .collect(),
        }
    }

    fn slot_mut(&mut self, id: &DeviceId) -> Result<&mut Slot, Response> {
        self.slots
            .iter_mut()
            .find(|s| &s.driver.info().id == id)
            .ok_or_else(|| Response::Error {
                message: format!("device {id} is not connected"),
            })
    }

    // ---------------------------------------------------------------- requests

    pub fn handle(&mut self, req: Request) -> Response {
        self.handle_inner(req).unwrap_or_else(|r| r)
    }

    fn handle_inner(&mut self, req: Request) -> Result<Response, Response> {
        let err = |m: String| Response::Error { message: m };
        Ok(match req {
            Request::Hello { .. } => Response::Hello {
                service_version: embersync_core::APP_VERSION.into(),
                protocol: PROTOCOL_VERSION,
            },
            Request::GetState => {
                crate::hwmon::demand(); // the UI is open: keep fan/temperature readings fresh
                Response::State {
                    state: Box::new(self.state()),
                }
            }
            Request::GetFrame => Response::Frame {
                frame: self.snapshot(),
            },
            Request::ListEffects => Response::Effects {
                effects: self.effect_descriptors(),
            },
            Request::SetLighting { mut lighting } => {
                lighting.brightness = lighting.brightness.min(100);
                self.cfg.active_profile_mut().lighting = lighting;
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::SetBrightness { brightness } => {
                self.cfg.active_profile_mut().lighting.brightness = brightness.min(100);
                self.cfg_dirty = true;
                self.needs_render = true;
                Response::Ok
            }
            Request::ActivateProfile { id } => {
                if !self.activate_profile(&id, true) {
                    return Err(err(format!("no profile '{id}'")));
                }
                Response::Ok
            }
            Request::SaveProfile { mut profile } => {
                profile.id = embersync_core::profile::Profile::sanitize_id(&profile.id);
                profile.lighting.brightness = profile.lighting.brightness.min(100);
                profile.name = profile.name.trim().chars().take(48).collect();
                if profile.name.is_empty() {
                    profile.name = profile.id.clone();
                }
                match self.cfg.profiles.iter_mut().find(|p| p.id == profile.id) {
                    Some(p) => *p = profile,
                    None => self.cfg.profiles.push(profile),
                }
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::DeleteProfile { id } => {
                if self.cfg.profiles.len() <= 1 {
                    return Err(err("cannot delete the last profile".into()));
                }
                self.cfg.profiles.retain(|p| p.id != id);
                if self.cfg.active_profile == id {
                    let first = self.cfg.profiles[0].id.clone();
                    self.activate_profile(&first, true);
                }
                self.cfg_dirty = true;
                Response::Ok
            }
            Request::SetDeviceSetting { device, key, value } => {
                let slot = self.slot_mut(&device)?;
                let kind = slot
                    .driver
                    .info()
                    .settings
                    .iter()
                    .find(|s| s.key == key)
                    .map(|d| d.kind.clone());
                slot.driver
                    .apply_setting(&key, &value)
                    .map_err(|e| err(e.to_string()))?;
                if !matches!(kind, Some(SettingKind::Action { .. })) {
                    slot.values.insert(key.clone(), value.clone());
                    self.cfg
                        .active_profile_mut()
                        .device_settings
                        .entry(device)
                        .or_default()
                        .insert(key, value);
                    self.cfg_dirty = true;
                }
                Response::Ok
            }
            Request::RefreshDeviceStatus { device } => {
                refresh_status(self.slot_mut(&device)?);
                Response::Ok
            }
            Request::SetPlacement { device, placement } => {
                self.cfg.layout.placements.insert(device, placement.sanitized());
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::ResizeZone { device, zone, leds } => {
                let slot = self.slot_mut(&device)?;
                slot.driver
                    .resize_zone(&zone, leds)
                    .map_err(|e| err(e.to_string()))?;
                self.cfg.zone_sizes.entry(device).or_default().insert(zone, leds);
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::SetDeviceEnabled { device, enabled } => {
                if enabled {
                    self.cfg.disabled_devices.remove(&device);
                } else {
                    self.cfg.disabled_devices.insert(device);
                }
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::RenameDevice { device, name } => {
                let name: String = name.trim().chars().take(64).collect();
                if name.is_empty() {
                    self.cfg.device_names.remove(&device);
                } else {
                    self.cfg.device_names.insert(device, name);
                }
                self.cfg_dirty = true;
                Response::Ok
            }
            Request::Identify { device } => {
                self.slot_mut(&device)?.identify_until = Some(Instant::now() + IDENTIFY_FOR);
                self.needs_render = true;
                Response::Ok
            }
            Request::Rescan => {
                self.discovery.reset_backoff();
                self.scan();
                Response::Ok
            }
            Request::SetNetworkDevices { devices } => {
                self.cfg.network_devices = devices;
                self.cfg.validate();
                self.cfg_dirty = true;
                self.sync_virtual_devices();
                self.rebuild();
                Response::Ok
            }
            Request::SetOpenRgb { bridge } => {
                self.cfg.openrgb = bridge;
                self.cfg_dirty = true;
                Response::Ok
            }
            Request::SetRender { render } => {
                self.cfg.render = render;
                self.cfg.validate();
                self.cfg_dirty = true;
                self.rebuild();
                Response::Ok
            }
            Request::SetPlayback { playback } => {
                let was_paused = self.cfg.playback.paused;
                if playback.rotate_minutes != self.cfg.playback.rotate_minutes {
                    self.last_rotate = Instant::now();
                }
                self.cfg.playback = playback;
                self.cfg.validate();
                if self.cfg.playback.paused != was_paused {
                    let now = Instant::now();
                    if self.cfg.playback.paused {
                        self.paused_t = Some(now.duration_since(self.effect_start).as_secs_f32());
                    } else if let Some(t) = self.paused_t.take() {
                        self.effect_start = now.checked_sub(Duration::from_secs_f32(t)).unwrap_or(now);
                    }
                    self.needs_render = true;
                }
                self.cfg_dirty = true;
                Response::Ok
            }
            Request::StepEffect { direction } => {
                self.step_effect(direction);
                Response::Ok
            }
            Request::SetFanMode { fan, mode } => {
                if mode == embersync_core::fans::FanMode::Bios {
                    self.cfg.fans.remove(&fan);
                } else {
                    self.cfg.fans.insert(fan, mode);
                }
                self.cfg.validate();
                self.cfg_dirty = true;
                self.push_fans();
                Response::Ok
            }
            Request::SetRamLighting { enabled } => {
                self.cfg.ram_lighting = enabled;
                self.cfg_dirty = true;
                if !enabled {
                    self.slots.retain(|s| !s.driver.hw_key().starts_with("smbus:"));
                } else {
                    self.scan_ram();
                }
                self.rebuild();
                Response::Ok
            }
            Request::SetDemoDevices { enabled } => {
                self.cfg.demo_devices = enabled;
                self.cfg_dirty = true;
                self.sync_virtual_devices();
                self.rebuild();
                Response::Ok
            }
            Request::ReloadPlugins => {
                self.reload_plugins();
                Response::Ok
            }
            Request::SetPluginEnabled { id, enabled } => {
                self.cfg.plugins.enabled.insert(id, enabled);
                self.cfg_dirty = true;
                self.reload_plugins();
                Response::Ok
            }
            Request::SetPluginPermissions { id, granted } => {
                self.cfg.plugins.granted.insert(id, granted);
                self.cfg_dirty = true;
                self.reload_plugins();
                Response::Ok
            }
            Request::SetDeveloperMode { enabled } => {
                self.cfg.plugins.developer_mode = enabled;
                self.cfg_dirty = true;
                self.reload_plugins();
                Response::Ok
            }
            Request::GetPluginLog { id } => Response::Log {
                lines: self.plugins.as_ref().map(|p| p.log(&id)).unwrap_or_default(),
            },
            Request::GetDiagnostics => Response::Diagnostics {
                report: self.diagnostics(),
            },
            Request::ResetSettings => {
                let ram = self.cfg.ram_lighting;
                self.cfg = ServiceConfig::default();
                self.cfg.ram_lighting = ram;
                self.cfg_dirty = true;
                self.paused_t = None;
                self.push_fans();
                self.rebuild();
                Response::Ok
            }
            Request::Shutdown => Response::Ok, // handled by the service loop
        })
    }

    fn reload_plugins(&mut self) {
        if let Some(p) = self.plugins.as_mut() {
            p.reload(&self.cfg.plugins);
        }
        self.rebuild();
    }

    /// Plain-text diagnostics. Shown to the user / saved locally on request — never uploaded.
    pub fn diagnostics(&self) -> String {
        use std::fmt::Write;
        let st = self.state();
        let mut r = String::new();
        let _ = writeln!(r, "EmberSync diagnostics — service v{}", st.service_version);
        let _ = writeln!(r, "Platform: {} {}", std::env::consts::OS, std::env::consts::ARCH);
        let _ = writeln!(r, "Uptime: {} s", st.stats.uptime_secs);
        let _ = writeln!(
            r,
            "Memory: working set {:.1} MB, private {:.1} MB",
            st.stats.working_set_bytes as f64 / 1_048_576.0,
            st.stats.private_bytes as f64 / 1_048_576.0
        );
        let _ = writeln!(
            r,
            "Engine: animated={} fps={:.1}/{} frame={}us writes/s={:.1} dedup={}",
            st.stats.animated,
            st.stats.measured_fps,
            st.stats.target_fps,
            st.stats.frame_time_us,
            st.stats.device_writes_per_sec,
            st.stats.frames_deduplicated
        );
        let _ = writeln!(r, "Inputs: {:?}", st.stats.active_inputs);
        let _ = writeln!(
            r,
            "Active profile: {} / effect {}",
            st.active_profile, st.lighting.base.effect
        );
        let _ = writeln!(r, "\nDevices ({}):", st.devices.len());
        for d in &st.devices {
            let _ = writeln!(
                r,
                "- {} [{}] driver={} support={:?} fw={:?} leds={} enabled={} write={}us error={:?}",
                d.display_name,
                d.info.id,
                d.info.driver,
                d.info.support,
                d.info.firmware,
                d.info.led_count(),
                d.enabled,
                self.slots
                    .iter()
                    .find(|s| s.driver.info().id == d.info.id)
                    .map_or(0, |s| s.driver.write_us()),
                d.last_error
            );
        }
        let _ = writeln!(r, "\nPlugins ({}):", st.plugins.len());
        for p in &st.plugins {
            let _ = writeln!(
                r,
                "- {} {} enabled={} loaded={} error={:?}",
                p.id, p.version, p.enabled, p.loaded, p.error
            );
        }
        let _ = writeln!(r, "\nWarnings:");
        for w in &st.warnings {
            let _ = writeln!(r, "- {w}");
        }
        r
    }
}

/// Hand a frame to the device's worker (non-blocking). Write errors, pauses and disconnects are
/// handled by the worker and observed via `reap_gone` / `last_error`.
fn send(s: &mut Slot, colors: &[Rgb], now: Instant, meter: &mut Meter) {
    s.driver.submit(colors);
    s.last_sent.clear();
    s.last_sent.extend_from_slice(colors);
    s.last_write = Some(now);
    meter.writes += 1;
}

fn apply_settings(slot: &mut Slot, settings: &BTreeMap<String, SettingValue>) {
    for (k, v) in settings {
        match slot.driver.apply_setting(k, v) {
            Ok(()) => {
                slot.values.insert(k.clone(), v.clone());
            }
            Err(e) => {
                tracing::warn!(device = %slot.driver.info().name, key = %k, error = %e, "could not apply saved setting");
                slot.last_error = Some(format!("{k}: {e}"));
            }
        }
    }
}

fn refresh_status(slot: &mut Slot) {
    slot.next_status = Instant::now() + STATUS_INTERVAL;
    match slot.driver.read_status() {
        Ok(v) => {
            for (k, val) in v {
                slot.values.insert(k, val);
            }
        }
        Err(e) => {
            slot.values.remove(keys::BATTERY);
            slot.values.remove(keys::CHARGING);
            tracing::debug!(device = %slot.driver.info().name, error = %e, "status read failed");
        }
    }
}

#[cfg(test)]
mod tests;
