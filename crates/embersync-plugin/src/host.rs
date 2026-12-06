//! Sandboxed WebAssembly plugin host (wasmi interpreter).
//!
//! Security boundary (enforced, not advisory):
//! - Plugins are WebAssembly modules. They can only call the 7 `ember.*` host functions below —
//!   no WASI, no filesystem, no network, no processes, no raw device access. Modules importing
//!   anything else are rejected at validation time.
//! - Host functions check the plugin's *effective* permissions (requested ∩ granted) on every call.
//! - Each effect instance runs in its own store: 32 MiB memory cap, fuel budget per call
//!   (bounds CPU time — an infinite loop is stopped, not waited on).
//! - A trap/out-of-fuel blanks that effect; after repeated faults the plugin is refused until it
//!   is reloaded. The engine and other effects keep running.

use crate::install::{data_dir, list_installed};
use crate::manifest::{ABI_VERSION, EffectDecl, Manifest};
use crate::permissions::{Permission, effective};
use embersync_core::Rgb;
use embersync_core::config::PluginSettings;
use embersync_core::effect::{
    EffectDescriptor, EffectSpec, InputSource, ParamDescriptor, ParamKind, ParamValue,
};
use embersync_core::ipc::PluginSummary;
use embersync_engine::effects::{Effect, EffectFactory, RenderCtx};
use embersync_engine::inputs::{AudioData, BANDS, ScreenData, SensorData};
use embersync_engine::plugins::PluginHost;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wasmi::{
    Caller, Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

pub const MEMORY_LIMIT: usize = 32 * 1024 * 1024;
/// Fuel per render call (≈ instructions). Bounds a frame to a few milliseconds in the interpreter.
pub const FUEL_PER_CALL: u64 = 8_000_000;
pub const FUEL_PER_CREATE: u64 = 50_000_000;
const MAX_FAULTS: u32 = 5;
const STORAGE_QUOTA: usize = 64 * 1024;
const LOG_LINES: usize = 200;
/// Words per encoded parameter (fixed stride keeps the guest decoder trivial).
pub const PARAM_STRIDE: usize = 9;

type Log = Arc<Mutex<VecDeque<String>>>;

fn push_log(log: &Log, line: String) {
    let mut l = log.lock().unwrap();
    if l.len() >= LOG_LINES {
        l.pop_front();
    }
    l.push_back(line);
}

struct Loaded {
    manifest: Manifest,
    module: Module,
    perms: Vec<Permission>,
    faults: Arc<AtomicU32>,
    wasm_hash: String,
}

struct Entry {
    id: String,
    name: String,
    version: String,
    source: String,
    requested: Vec<String>,
    effects: Vec<String>,
    error: Option<String>,
}

pub struct WasmPluginHost {
    root: PathBuf,
    engine: Engine,
    loaded: BTreeMap<String, Loaded>,
    entries: Vec<Entry>,
    logs: BTreeMap<String, Log>,
    app_version: String,
}

impl WasmPluginHost {
    pub fn new(root: PathBuf) -> Self {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        Self {
            root,
            engine: Engine::new(&cfg),
            loaded: BTreeMap::new(),
            entries: Vec::new(),
            logs: BTreeMap::new(),
            app_version: embersync_core::APP_VERSION.into(),
        }
    }

    #[doc(hidden)]
    pub fn with_app_version(mut self, v: &str) -> Self {
        self.app_version = v.into();
        self
    }

    fn log_for(&mut self, id: &str) -> Log {
        self.logs.entry(id.to_string()).or_default().clone()
    }
}

fn inputs_for(perms: &[Permission]) -> Vec<InputSource> {
    let mut v = Vec::new();
    if perms.contains(&Permission::ReadAudio) {
        v.push(InputSource::Audio);
    }
    if perms.contains(&Permission::ReadScreen) {
        v.push(InputSource::Screen);
    }
    if perms.contains(&Permission::ReadSensors) {
        v.push(InputSource::Sensors);
    }
    v
}

impl EffectFactory for WasmPluginHost {
    fn descriptors(&self) -> Vec<EffectDescriptor> {
        let mut out = Vec::new();
        for (id, l) in &self.loaded {
            if l.faults.load(Ordering::Relaxed) >= MAX_FAULTS {
                continue;
            }
            for e in &l.manifest.effects {
                out.push(EffectDescriptor {
                    id: format!("plugin:{id}/{}", e.id),
                    name: e.name.clone(),
                    description: format!("{} — by {}", e.description, l.manifest.author),
                    category: e.category.clone(),
                    params: e.params.clone(),
                    inputs: inputs_for(&l.perms),
                });
            }
        }
        out
    }

    fn create(&self, spec: &EffectSpec) -> Option<Box<dyn Effect>> {
        let rest = spec.effect.strip_prefix("plugin:")?;
        let (pid, eid) = rest.split_once('/')?;
        let l = self.loaded.get(pid)?;
        if l.faults.load(Ordering::Relaxed) >= MAX_FAULTS {
            return None;
        }
        let (index, decl) = l.manifest.effects.iter().enumerate().find(|(_, e)| e.id == eid)?;
        let log = self.logs.get(pid).cloned().unwrap_or_default();
        match WasmEffect::new(&self.engine, l, index, decl, spec, &self.root, log.clone()) {
            Ok(e) => Some(Box::new(e)),
            Err(e) => {
                push_log(&log, format!("[host] could not create effect '{eid}': {e}"));
                l.faults.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }
}

impl PluginHost for WasmPluginHost {
    fn reload(&mut self, settings: &PluginSettings) {
        let mut entries = Vec::new();
        let mut keep = BTreeMap::new();
        let mut seen = HashSet::new();
        for item in list_installed(&self.root, &self.app_version, settings.developer_mode) {
            match item {
                Err((dir, err)) => entries.push(Entry {
                    id: dir
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    name: "(invalid plugin)".into(),
                    version: String::new(),
                    source: dir.display().to_string(),
                    requested: vec![],
                    effects: vec![],
                    error: Some(err),
                }),
                Ok(p) => {
                    let id = p.manifest.id.clone();
                    if !seen.insert(id.clone()) {
                        continue; // installed copy wins over a dev folder with the same id
                    }
                    let enabled = settings.enabled.get(&id).copied().unwrap_or(false);
                    let granted = settings.granted.get(&id).cloned().unwrap_or_default();
                    let perms = effective(&p.manifest.permissions, &granted);
                    let mut error = None;
                    if enabled && !perms.contains(&Permission::RegisterEffects) {
                        error = Some("permission 'effects.register' not granted".into());
                    } else if enabled {
                        let wasm_path = p.dir.join(&p.manifest.entry);
                        let bytes = std::fs::read(&wasm_path).unwrap_or_default();
                        let hash = crate::package::sha256_hex(&bytes);
                        // Reuse the compiled module if unchanged (and keep its fault counter).
                        let reuse = self.loaded.remove(&id).filter(|l| l.wasm_hash == hash);
                        let module = match reuse {
                            Some(l) => Ok((l.module, l.faults)),
                            None => {
                                Module::new(&self.engine, &bytes).map(|m| (m, Arc::new(AtomicU32::new(0))))
                            }
                        };
                        match module {
                            Ok((module, faults)) => {
                                let log = self.log_for(&id);
                                push_log(
                                    &log,
                                    format!(
                                        "[host] loaded {} v{} with {:?}",
                                        id,
                                        p.manifest.version,
                                        perms.iter().map(|p| p.key()).collect::<Vec<_>>()
                                    ),
                                );
                                keep.insert(
                                    id.clone(),
                                    Loaded {
                                        manifest: p.manifest.clone(),
                                        module,
                                        perms,
                                        faults,
                                        wasm_hash: hash,
                                    },
                                );
                            }
                            Err(e) => error = Some(format!("WebAssembly failed to load: {e}")),
                        }
                    }
                    entries.push(Entry {
                        id: id.clone(),
                        name: p.manifest.name.clone(),
                        version: p.manifest.version.clone(),
                        source: p.record.source.label(),
                        requested: p.manifest.permissions.clone(),
                        effects: p
                            .manifest
                            .effects
                            .iter()
                            .map(|e| format!("plugin:{id}/{}", e.id))
                            .collect(),
                        error,
                    });
                }
            }
        }
        self.loaded = keep;
        self.entries = entries;
    }

    fn summaries(&self, settings: &PluginSettings) -> Vec<PluginSummary> {
        self.entries
            .iter()
            .map(|e| {
                let loaded = self.loaded.get(&e.id);
                let faulted = loaded.is_some_and(|l| l.faults.load(Ordering::Relaxed) >= MAX_FAULTS);
                PluginSummary {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    version: e.version.clone(),
                    enabled: settings.enabled.get(&e.id).copied().unwrap_or(false),
                    loaded: loaded.is_some() && !faulted,
                    requested_permissions: e.requested.clone(),
                    granted_permissions: settings.granted.get(&e.id).cloned().unwrap_or_default(),
                    effects: e.effects.clone(),
                    error: if faulted {
                        Some(format!("stopped after {MAX_FAULTS} crashes; re-enable to retry"))
                    } else {
                        e.error.clone()
                    },
                    source: e.source.clone(),
                }
            })
            .collect()
    }

    fn log(&self, id: &str) -> Vec<String> {
        self.logs
            .get(id)
            .map(|l| l.lock().unwrap().iter().cloned().collect())
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------ per-instance store

struct HostState {
    /// Guest memory, set right after instantiation. Host functions use this instead of
    /// `Caller::get_export`, which crashed (access violation) inside wasmi 2.0.5 during host calls.
    memory: Option<Memory>,
    perms: HashSet<Permission>,
    limits: StoreLimits,
    audio: AudioData,
    sensors: SensorData,
    screen: ScreenData,
    storage_path: PathBuf,
    storage: Option<BTreeMap<String, String>>,
    storage_dirty: bool,
    storage_last_write: Option<Instant>,
    log: Log,
    log_window: (Instant, u32),
    plugin_id: String,
}

impl HostState {
    fn storage(&mut self) -> &mut BTreeMap<String, String> {
        if self.storage.is_none() {
            let m = std::fs::read(&self.storage_path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            self.storage = Some(m);
        }
        self.storage.get_or_insert_with(BTreeMap::new)
    }

    fn flush_storage(&mut self, force: bool) {
        if !self.storage_dirty {
            return;
        }
        if !force
            && self
                .storage_last_write
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return; // throttle: a plugin writing every frame must not hammer the disk
        }
        if let Some(m) = &self.storage {
            let _ = embersync_core::config::save_json(&self.storage_path, m);
        }
        self.storage_dirty = false;
        self.storage_last_write = Some(Instant::now());
    }
}

fn mem_of(caller: &Caller<'_, HostState>) -> Option<Memory> {
    caller.data().memory
}

fn read_bytes(caller: &Caller<'_, HostState>, ptr: i32, len: i32, max: usize) -> Option<Vec<u8>> {
    let (ptr, len) = (usize::try_from(ptr).ok()?, usize::try_from(len).ok()?);
    if len > max {
        return None;
    }
    let mem = mem_of(caller)?;
    mem.data(caller)
        .get(ptr..ptr.checked_add(len)?)
        .map(|s| s.to_vec())
}

fn write_bytes(caller: &mut Caller<'_, HostState>, ptr: i32, data: &[u8]) -> bool {
    let Ok(ptr) = usize::try_from(ptr) else {
        return false;
    };
    let Some(mem) = mem_of(caller) else { return false };
    match mem.data_mut(caller).get_mut(ptr..ptr.saturating_add(data.len())) {
        Some(dst) if dst.len() == data.len() => {
            dst.copy_from_slice(data);
            true
        }
        _ => false,
    }
}

fn linker(engine: &Engine) -> Linker<HostState> {
    let mut l = Linker::<HostState>::new(engine);
    let _ = l.func_wrap(
        "ember",
        "log",
        |c: Caller<'_, HostState>, level: i32, ptr: i32, len: i32| {
            let Some(bytes) = read_bytes(&c, ptr, len, 1024) else {
                return;
            };
            let mut c = c;
            let st = c.data_mut();
            // Rate limit: 100 lines per 10 s per instance.
            if st.log_window.0.elapsed() > Duration::from_secs(10) {
                st.log_window = (Instant::now(), 0);
            }
            st.log_window.1 += 1;
            if st.log_window.1 > 100 {
                return;
            }
            let lvl = match level {
                0 => "error",
                1 => "warn",
                2 => "info",
                _ => "debug",
            };
            let text: String = String::from_utf8_lossy(&bytes)
                .chars()
                .filter(|c| !c.is_control())
                .take(300)
                .collect();
            push_log(&st.log, format!("[{lvl}] {text}"));
            tracing::debug!(plugin = %st.plugin_id, "{text}");
        },
    );
    let _ = l.func_wrap("ember", "audio_level", |c: Caller<'_, HostState>| -> f32 {
        let s = c.data();
        if s.perms.contains(&Permission::ReadAudio) {
            s.audio.level
        } else {
            -1.0
        }
    });
    let _ = l.func_wrap(
        "ember",
        "audio_bands",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            if !c.data().perms.contains(&Permission::ReadAudio) {
                return -1;
            }
            let n = (len.max(0) as usize).min(BANDS);
            let bytes: Vec<u8> = c.data().audio.bands[..n]
                .iter()
                .flat_map(|b| b.to_le_bytes())
                .collect();
            if write_bytes(&mut c, ptr, &bytes) {
                n as i32
            } else {
                -2
            }
        },
    );
    let _ = l.func_wrap("ember", "sensor", |c: Caller<'_, HostState>, id: i32| -> f32 {
        let s = c.data();
        if !s.perms.contains(&Permission::ReadSensors) {
            return f32::NAN;
        }
        match id {
            0 => s.sensors.cpu_load,
            1 => s.sensors.mem_load,
            2 => s.sensors.cpu_temp,
            _ => None,
        }
        .unwrap_or(f32::NAN)
    });
    let _ = l.func_wrap(
        "ember",
        "screen_sample",
        |c: Caller<'_, HostState>, x: f32, y: f32| -> i32 {
            let s = c.data();
            if !s.perms.contains(&Permission::ReadScreen)
                || s.screen.width == 0
                || !x.is_finite()
                || !y.is_finite()
            {
                return -1;
            }
            let (w, h) = (s.screen.width as usize, s.screen.height as usize);
            let px = ((x.clamp(0.0, 1.0) * w as f32) as usize).min(w - 1);
            let py = ((y.clamp(0.0, 1.0) * h as f32) as usize).min(h - 1);
            s.screen
                .pixels
                .get(py * w + px)
                .map_or(-1, |c| ((c.r as i32) << 16) | ((c.g as i32) << 8) | c.b as i32)
        },
    );
    let _ = l.func_wrap(
        "ember",
        "storage_get",
        |mut c: Caller<'_, HostState>, kp: i32, kl: i32, op: i32, cap: i32| -> i32 {
            if !c.data().perms.contains(&Permission::Storage) {
                return -1;
            }
            let Some(k) = read_bytes(&c, kp, kl, 128) else {
                return -5;
            };
            let key = String::from_utf8_lossy(&k).to_string();
            let Some(v) = c.data_mut().storage().get(&key).cloned() else {
                return -2;
            };
            if v.len() > cap.max(0) as usize {
                return -3;
            }
            if write_bytes(&mut c, op, v.as_bytes()) {
                v.len() as i32
            } else {
                -5
            }
        },
    );
    let _ = l.func_wrap(
        "ember",
        "storage_set",
        |mut c: Caller<'_, HostState>, kp: i32, kl: i32, vp: i32, vl: i32| -> i32 {
            if !c.data().perms.contains(&Permission::Storage) {
                return -1;
            }
            let (Some(k), Some(v)) = (read_bytes(&c, kp, kl, 128), read_bytes(&c, vp, vl, STORAGE_QUOTA))
            else {
                return -5;
            };
            let (key, val) = (
                String::from_utf8_lossy(&k).to_string(),
                String::from_utf8_lossy(&v).to_string(),
            );
            let st = c.data_mut();
            let used: usize = st
                .storage()
                .iter()
                .filter(|(kk, _)| **kk != key)
                .map(|(kk, vv)| kk.len() + vv.len())
                .sum();
            if used + key.len() + val.len() > STORAGE_QUOTA {
                return -4;
            }
            st.storage().insert(key, val);
            st.storage_dirty = true;
            st.flush_storage(false);
            0
        },
    );
    l
}

/// Encode parameters for the guest: `PARAM_STRIDE` little-endian u32 words per parameter, in
/// manifest order. Float → f32 bits; Bool → 0/1; Color → 0x00RRGGBB; Choice → option index;
/// Palette → count followed by up to 8 colours.
pub fn encode_params(params: &[ParamDescriptor], spec: &EffectSpec) -> Vec<u8> {
    let mut words = vec![0u32; params.len() * PARAM_STRIDE];
    let rgb = |c: Rgb| ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32;
    for (i, p) in params.iter().enumerate() {
        let v = spec
            .params
            .get(&p.key)
            .and_then(|v| p.sanitize(v))
            .unwrap_or_else(|| p.default.clone());
        let w = &mut words[i * PARAM_STRIDE..(i + 1) * PARAM_STRIDE];
        match v {
            ParamValue::Float(f) => w[0] = f.to_bits(),
            ParamValue::Bool(b) => w[0] = b as u32,
            ParamValue::Color(c) => w[0] = rgb(c),
            ParamValue::Choice(c) => {
                if let ParamKind::Choice { options } = &p.kind {
                    w[0] = options.iter().position(|(k, _)| *k == c).unwrap_or(0) as u32;
                }
            }
            ParamValue::Palette(pal) => {
                let n = pal.len().min(PARAM_STRIDE - 1);
                w[0] = n as u32;
                for (j, c) in pal.iter().take(n).enumerate() {
                    w[1 + j] = rgb(*c);
                }
            }
        }
    }
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

struct WasmEffect {
    store: Store<HostState>,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    render: TypedFunc<(i32, f32, f32, i32, i32, i32), ()>,
    destroy: TypedFunc<i32, ()>,
    handle: i32,
    animated: bool,
    cap: usize,
    pos_ptr: i32,
    out_ptr: i32,
    faulted: bool,
    faults: Arc<AtomicU32>,
    log: Log,
    slow_warned: bool,
    scratch: Vec<u8>,
}

impl WasmEffect {
    fn new(
        engine: &Engine,
        l: &Loaded,
        index: usize,
        decl: &EffectDecl,
        spec: &EffectSpec,
        root: &Path,
        log: Log,
    ) -> Result<Self, String> {
        let state = HostState {
            memory: None,
            perms: l.perms.iter().copied().collect(),
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY_LIMIT)
                .instances(1)
                .trap_on_grow_failure(true)
                .build(),
            audio: AudioData::default(),
            sensors: SensorData::default(),
            screen: ScreenData::default(),
            storage_path: data_dir(root, &l.manifest.id).join("storage.json"),
            storage: None,
            storage_dirty: false,
            storage_last_write: None,
            log: log.clone(),
            log_window: (Instant::now(), 0),
            plugin_id: l.manifest.id.clone(),
        };
        let mut store = Store::new(engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(FUEL_PER_CREATE).map_err(|e| e.to_string())?;
        let instance = linker(engine)
            .instantiate_and_start(&mut store, &l.module)
            .map_err(|e| e.to_string())?;
        let memory = instance.get_memory(&store, "memory").ok_or("no memory export")?;
        store.data_mut().memory = Some(memory);
        let abi: TypedFunc<(), i32> = instance
            .get_typed_func(&store, "ember_abi_version")
            .map_err(|e| e.to_string())?;
        let v = abi.call(&mut store, ()).map_err(|e| e.to_string())?;
        if v != ABI_VERSION {
            return Err(format!("plugin uses ABI v{v}, host supports v{ABI_VERSION}"));
        }
        let alloc: TypedFunc<i32, i32> = instance
            .get_typed_func(&store, "ember_alloc")
            .map_err(|e| e.to_string())?;
        let create: TypedFunc<(i32, i32, i32), i32> = instance
            .get_typed_func(&store, "ember_effect_create")
            .map_err(|e| e.to_string())?;
        let render = instance
            .get_typed_func(&store, "ember_effect_render")
            .map_err(|e| e.to_string())?;
        let destroy = instance
            .get_typed_func(&store, "ember_effect_destroy")
            .map_err(|e| e.to_string())?;
        let params = encode_params(&decl.params, spec);
        let pptr = alloc
            .call(&mut store, params.len().max(4) as i32)
            .map_err(|e| e.to_string())?;
        let ok = memory
            .data_mut(&mut store)
            .get_mut(pptr as usize..pptr as usize + params.len())
            .map(|d| d.copy_from_slice(&params));
        if ok.is_none() {
            return Err("ember_alloc returned an invalid pointer".into());
        }
        let handle = create
            .call(&mut store, (index as i32, pptr, (params.len() / 4) as i32))
            .map_err(|e| e.to_string())?;
        if handle < 0 {
            return Err(format!("ember_effect_create returned error {handle}"));
        }
        let animated = instance
            .get_typed_func::<i32, i32>(&store, "ember_effect_animated")
            .ok()
            .and_then(|f| f.call(&mut store, handle).ok())
            .is_none_or(|a| a != 0);
        Ok(Self {
            store,
            memory,
            alloc,
            render,
            destroy,
            handle,
            animated,
            cap: 0,
            pos_ptr: 0,
            out_ptr: 0,
            faulted: false,
            faults: l.faults.clone(),
            log,
            slow_warned: false,
            scratch: Vec::new(),
        })
    }

    fn fault(&mut self, what: String) {
        self.faulted = true;
        let n = self.faults.fetch_add(1, Ordering::Relaxed) + 1;
        push_log(
            &self.log,
            format!("[host] effect stopped: {what} (fault {n}/{MAX_FAULTS})"),
        );
        tracing::warn!("plugin effect fault: {what}");
    }
}

impl Effect for WasmEffect {
    fn animated(&self) -> bool {
        self.animated
    }

    fn render(&mut self, ctx: &RenderCtx<'_>, out: &mut [Rgb]) {
        let n = out.len();
        if self.faulted || n == 0 {
            out.fill(Rgb::BLACK);
            return;
        }
        if n > self.cap {
            let r = (|| -> Result<(i32, i32), wasmi::Error> {
                self.store.set_fuel(FUEL_PER_CALL)?;
                let p = self.alloc.call(&mut self.store, (n * 8) as i32)?;
                let o = self.alloc.call(&mut self.store, (n * 3) as i32)?;
                Ok((p, o))
            })();
            match r {
                Ok((p, o)) => {
                    self.pos_ptr = p;
                    self.out_ptr = o;
                    self.cap = n;
                }
                Err(e) => {
                    self.fault(format!("allocation failed: {e}"));
                    out.fill(Rgb::BLACK);
                    return;
                }
            }
        }
        {
            let st = self.store.data_mut();
            if st.perms.contains(&Permission::ReadAudio) {
                st.audio = ctx.inputs.audio.clone();
            }
            if st.perms.contains(&Permission::ReadSensors) {
                st.sensors = ctx.inputs.sensors.clone();
            }
            if st.perms.contains(&Permission::ReadScreen) {
                st.screen.width = ctx.inputs.screen.width;
                st.screen.height = ctx.inputs.screen.height;
                st.screen.pixels.clear();
                st.screen.pixels.extend_from_slice(&ctx.inputs.screen.pixels);
            }
        }
        self.scratch.clear();
        for p in ctx.positions {
            self.scratch.extend_from_slice(&p[0].to_le_bytes());
            self.scratch.extend_from_slice(&p[1].to_le_bytes());
        }
        let (pp, op) = (self.pos_ptr as usize, self.out_ptr as usize);
        let ok = self
            .memory
            .data_mut(&mut self.store)
            .get_mut(pp..pp + self.scratch.len())
            .map(|d| d.copy_from_slice(&self.scratch))
            .is_some();
        if !ok {
            self.fault("guest buffer out of bounds".into());
            out.fill(Rgb::BLACK);
            return;
        }
        let t0 = Instant::now();
        let call = self.store.set_fuel(FUEL_PER_CALL).and_then(|_| {
            self.render.call(
                &mut self.store,
                (self.handle, ctx.t, ctx.dt, self.pos_ptr, n as i32, self.out_ptr),
            )
        });
        if let Err(e) = call {
            let msg = e.to_string();
            let msg = if msg.contains("fuel") {
                format!("exceeded its CPU budget ({msg})")
            } else {
                format!("crashed: {msg}")
            };
            self.fault(msg);
            out.fill(Rgb::BLACK);
            return;
        }
        let el = t0.elapsed();
        if el > Duration::from_millis(8) && !self.slow_warned {
            self.slow_warned = true;
            push_log(
                &self.log,
                format!("[host] warning: render took {} ms for {n} LEDs", el.as_millis()),
            );
        }
        match self.memory.data(&self.store).get(op..op + n * 3) {
            Some(bytes) => {
                let (triples, _) = bytes.as_chunks::<3>();
                for (o, c) in out.iter_mut().zip(triples) {
                    *o = Rgb::new(c[0], c[1], c[2]);
                }
            }
            None => {
                self.fault("output buffer out of bounds".into());
                out.fill(Rgb::BLACK);
            }
        }
        self.store.data_mut().flush_storage(false);
    }
}

impl Drop for WasmEffect {
    fn drop(&mut self) {
        let _ = self.store.set_fuel(FUEL_PER_CALL);
        let _ = self.destroy.call(&mut self.store, self.handle);
        self.store.data_mut().flush_storage(true);
    }
}

#[cfg(test)]
mod tests;
