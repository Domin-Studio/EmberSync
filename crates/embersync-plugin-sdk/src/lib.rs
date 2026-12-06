//! # EmberSync Plugin SDK
//!
//! Write lighting effects in Rust, compile them to WebAssembly, and EmberSync runs them in a
//! sandbox. You never touch the ABI directly:
//!
//! ```ignore
//! use embersync_plugin_sdk::*;
//!
//! struct Pulse { color: Rgb, speed: f32 }
//!
//! impl Effect for Pulse {
//!     fn new(p: &Params) -> Self {
//!         Self { color: p.color(0), speed: p.float(1) }   // indices follow the manifest's params
//!     }
//!     fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
//!         let v = (f.t * self.speed).sin() * 0.5 + 0.5;
//!         out.fill(self.color.scale(v));
//!     }
//! }
//!
//! ember_plugin!(Pulse);   // one type per effect, in manifest order
//! ```
//!
//! Build with `cargo build --release --target wasm32-unknown-unknown`, then
//! `ember-dev pack` to create the `.emberplugin` package.
//!
//! The host API ([`host`]) only works for permissions your manifest requests **and** the user
//! grants; otherwise calls return `None`/an error instead of data.

#![warn(missing_docs)]

/// Small, deterministic helpers for effects (noise, randomness, easing). Allocation-free.
pub mod util {
    /// Integer hash (PCG-style output permutation).
    pub fn hash(mut n: u32) -> u32 {
        n = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let w = ((n >> ((n >> 28) + 4)) ^ n).wrapping_mul(277_803_737);
        (w >> 22) ^ w
    }
    /// Hash to a float in `0..1`.
    pub fn rand01(n: u32) -> f32 {
        (hash(n) >> 8) as f32 / (1u32 << 24) as f32
    }
    /// Smooth Hermite step between `e0` and `e1`.
    pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    /// Fractional part.
    pub fn fract(x: f32) -> f32 {
        x - x.floor()
    }
    /// 2-D value noise in `0..1`, smooth in both axes.
    pub fn noise2(x: f32, y: f32) -> f32 {
        let (xi, yi) = (x.floor() as i32, y.floor() as i32);
        let (xf, yf) = (fract(x), fract(y));
        let h = |a: i32, b: i32| {
            rand01((a as u32).wrapping_mul(73_856_093) ^ (b as u32).wrapping_mul(19_349_663))
        };
        let s = |t: f32| t * t * (3.0 - 2.0 * t);
        let top = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * s(xf);
        let bottom = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * s(xf);
        top + (bottom - top) * s(yf)
    }
    /// Layered noise (`octaves` ≤ 6) in `0..1`.
    pub fn fbm(x: f32, y: f32, octaves: u32) -> f32 {
        let (mut v, mut amp, mut freq, mut norm) = (0.0, 0.5, 1.0, 0.0);
        for _ in 0..octaves.clamp(1, 6) {
            v += noise2(x * freq, y * freq) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        v / norm
    }
    /// Tiny seeded RNG (xorshift64*).
    pub struct Rng(u64);
    impl Rng {
        /// New generator; any seed works.
        pub fn new(seed: u64) -> Self {
            Self(seed | 1)
        }
        /// Next float in `0..1`.
        pub fn next_f32(&mut self) -> f32 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
        }
        /// Next float in `lo..hi`.
        pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.next_f32()
        }
    }
}

/// Helpers for unit-testing effects natively (`cargo test`), without EmberSync running.
pub mod testing {
    use super::{Effect, Frame, PARAM_STRIDE, Params, Rgb};

    /// Build [`Params`] in manifest order.
    #[derive(Default)]
    pub struct ParamsBuilder(Vec<u32>);
    impl ParamsBuilder {
        fn push(mut self, words: &[u32]) -> Self {
            let mut slot = [0u32; PARAM_STRIDE];
            slot[..words.len().min(PARAM_STRIDE)].copy_from_slice(&words[..words.len().min(PARAM_STRIDE)]);
            self.0.extend_from_slice(&slot);
            self
        }
        /// Next parameter is a float.
        pub fn float(self, v: f32) -> Self {
            self.push(&[v.to_bits()])
        }
        /// Next parameter is a bool.
        pub fn bool(self, v: bool) -> Self {
            self.push(&[v as u32])
        }
        /// Next parameter is a colour (`0xRRGGBB`).
        pub fn color(self, rgb: u32) -> Self {
            self.push(&[rgb])
        }
        /// Next parameter is a choice index.
        pub fn choice(self, i: u32) -> Self {
            self.push(&[i])
        }
        /// Next parameter is a palette (`0xRRGGBB` each, up to 8).
        pub fn palette(self, colors: &[u32]) -> Self {
            let mut w = vec![colors.len().min(8) as u32];
            w.extend(colors.iter().take(8));
            self.push(&w)
        }
        /// Finish.
        pub fn build(self) -> Params {
            Params::from_words(self.0)
        }
    }

    /// A `cols`×`rows` grid of LED positions covering the canvas.
    pub fn grid(cols: usize, rows: usize) -> Vec<[f32; 2]> {
        (0..cols * rows)
            .map(|i| {
                [
                    ((i % cols) as f32 + 0.5) / cols as f32,
                    ((i / cols) as f32 + 0.5) / rows as f32,
                ]
            })
            .collect()
    }

    /// Render `frames` frames at 30 fps and return every frame.
    pub fn render_frames<E: Effect>(params: &Params, positions: &[[f32; 2]], frames: usize) -> Vec<Vec<Rgb>> {
        let mut e = E::new(params);
        let mut out = Vec::with_capacity(frames);
        for i in 0..frames {
            let mut buf = vec![Rgb::BLACK; positions.len()];
            e.render(
                &Frame {
                    t: i as f32 / 30.0,
                    dt: 1.0 / 30.0,
                    positions,
                },
                &mut buf,
            );
            out.push(buf);
        }
        out
    }

    /// Assert an effect is alive: not all black, and (if animated) changes over time.
    pub fn assert_lively<E: Effect>(params: &Params) {
        let pos = grid(24, 6);
        let frames = render_frames::<E>(params, &pos, 120);
        assert!(
            frames.iter().any(|f| f.iter().any(|c| *c != Rgb::BLACK)),
            "effect never lights anything"
        );
        let e = E::new(params);
        if e.animated() {
            assert!(
                frames.windows(2).any(|w| w[0] != w[1]),
                "animated effect never changes"
            );
        }
    }
}

/// ABI version implemented by this SDK.
pub const ABI_VERSION: i32 = 1;
/// Words per encoded parameter (must match the host).
pub const PARAM_STRIDE: usize = 9;

/// An RGB colour (3 bytes, layout-compatible with the host's output buffer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct Rgb {
    /// Red
    pub r: u8,
    /// Green
    pub g: u8,
    /// Blue
    pub b: u8,
}

impl Rgb {
    /// Black.
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    /// White.
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);

    /// New colour.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    /// From `0x00RRGGBB`.
    pub const fn from_u32(v: u32) -> Self {
        Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    /// Scale brightness, `f` in 0..=1.
    pub fn scale(self, f: f32) -> Self {
        let f = f.clamp(0.0, 1.0);
        Self::new(
            (self.r as f32 * f) as u8,
            (self.g as f32 * f) as u8,
            (self.b as f32 * f) as u8,
        )
    }
    /// Additive blend, clamped per channel (for overlapping light sources).
    pub fn saturating_add(self, o: Rgb) -> Self {
        Self::new(
            self.r.saturating_add(o.r),
            self.g.saturating_add(o.g),
            self.b.saturating_add(o.b),
        )
    }
    /// Linear blend towards `o`, `t` in 0..=1.
    pub fn lerp(self, o: Rgb, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        Self::new(l(self.r, o.r), l(self.g, o.g), l(self.b, o.b))
    }
    /// HSV → RGB (`h` degrees, `s`/`v` 0..=1).
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        let h = (h % 360.0 + 360.0) % 360.0 / 60.0;
        let i = h as u32;
        let f = h - i as f32;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
        let (r, g, b) = match i {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        Self::new((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
    }
}

/// Per-frame input.
pub struct Frame<'a> {
    /// Seconds since the effect started.
    pub t: f32,
    /// Seconds since the previous frame.
    pub dt: f32,
    /// Position of every LED on the shared canvas, `[x, y]` in 0..=1 (y grows downwards).
    pub positions: &'a [[f32; 2]],
}

/// Effect parameters, in the order declared in `ember-plugin.json` (already validated and
/// clamped by the host).
pub struct Params {
    words: Vec<u32>,
}

impl Params {
    /// Build from raw words (used by the generated glue and in tests).
    pub fn from_words(words: Vec<u32>) -> Self {
        Self { words }
    }
    fn word(&self, i: usize, k: usize) -> u32 {
        self.words.get(i * PARAM_STRIDE + k).copied().unwrap_or(0)
    }
    /// A `float` parameter.
    pub fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.word(i, 0))
    }
    /// A `bool` parameter.
    pub fn bool(&self, i: usize) -> bool {
        self.word(i, 0) != 0
    }
    /// A `color` parameter.
    pub fn color(&self, i: usize) -> Rgb {
        Rgb::from_u32(self.word(i, 0))
    }
    /// A `choice` parameter: index of the selected option.
    pub fn choice(&self, i: usize) -> usize {
        self.word(i, 0) as usize
    }
    /// A `palette` parameter (1..=8 colours).
    pub fn palette(&self, i: usize) -> Vec<Rgb> {
        let n = (self.word(i, 0) as usize).min(PARAM_STRIDE - 1);
        (0..n).map(|k| Rgb::from_u32(self.word(i, 1 + k))).collect()
    }
}

/// Implement this for each effect your plugin provides.
pub trait Effect {
    /// Create an instance with the user's parameters.
    fn new(params: &Params) -> Self
    where
        Self: Sized;
    /// Fill `out` (same length as `frame.positions`). Called up to the user's frame rate.
    fn render(&mut self, frame: &Frame, out: &mut [Rgb]);
    /// Return `false` if the output only depends on the parameters (rendered once, zero CPU).
    fn animated(&self) -> bool {
        true
    }
}

/// Sample a palette at `t` (0..=1, wraps).
pub fn sample_palette(p: &[Rgb], t: f32) -> Rgb {
    match p.len() {
        0 => Rgb::BLACK,
        1 => p[0],
        n => {
            let x = (t.rem_euclid(1.0)) * n as f32;
            let i = (x as usize).min(n - 1);
            p[i].lerp(p[(i + 1) % n], x - i as f32)
        }
    }
}

/// Host functions. Each returns `None` if the permission was not granted or data is unavailable.
pub mod host {
    use super::Rgb;

    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "ember")]
    unsafe extern "C" {
        #[link_name = "log"]
        fn ember_log(level: i32, ptr: *const u8, len: i32);
        #[link_name = "audio_level"]
        fn ember_audio_level() -> f32;
        #[link_name = "audio_bands"]
        fn ember_audio_bands(ptr: *mut f32, len: i32) -> i32;
        #[link_name = "sensor"]
        fn ember_sensor(id: i32) -> f32;
        #[link_name = "screen_sample"]
        fn ember_screen_sample(x: f32, y: f32) -> i32;
        #[link_name = "storage_get"]
        fn ember_storage_get(kp: *const u8, kl: i32, op: *mut u8, cap: i32) -> i32;
        #[link_name = "storage_set"]
        fn ember_storage_set(kp: *const u8, kl: i32, vp: *const u8, vl: i32) -> i32;
    }

    // Native stubs so plugin crates can be unit-tested on the host machine.
    #[cfg(not(target_arch = "wasm32"))]
    mod stubs {
        pub unsafe fn ember_log(_: i32, _: *const u8, _: i32) {}
        pub unsafe fn ember_audio_level() -> f32 {
            -1.0
        }
        pub unsafe fn ember_audio_bands(_: *mut f32, _: i32) -> i32 {
            -1
        }
        pub unsafe fn ember_sensor(_: i32) -> f32 {
            f32::NAN
        }
        pub unsafe fn ember_screen_sample(_: f32, _: f32) -> i32 {
            -1
        }
        pub unsafe fn ember_storage_get(_: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
            -1
        }
        pub unsafe fn ember_storage_set(_: *const u8, _: i32, _: *const u8, _: i32) -> i32 {
            -1
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    use stubs::*;

    /// Log levels for [`log`].
    #[derive(Clone, Copy)]
    pub enum Level {
        /// Error
        Error = 0,
        /// Warning
        Warn = 1,
        /// Info
        Info = 2,
        /// Debug
        Debug = 3,
    }

    /// Write to the plugin's log (visible under Marketplace → Installed → Log). Rate-limited.
    pub fn log(level: Level, msg: &str) {
        unsafe { ember_log(level as i32, msg.as_ptr(), msg.len().min(1024) as i32) }
    }

    /// Overall system-audio level 0..=1 (`audio.read`).
    pub fn audio_level() -> Option<f32> {
        let v = unsafe { ember_audio_level() };
        (v >= 0.0).then_some(v)
    }

    /// 16 log-spaced frequency bands, low → high, 0..=1 (`audio.read`).
    pub fn audio_bands() -> Option<[f32; 16]> {
        let mut b = [0f32; 16];
        let n = unsafe { ember_audio_bands(b.as_mut_ptr(), 16) };
        (n >= 0).then_some(b)
    }

    /// System sensors (`sensors.read`).
    #[derive(Clone, Copy)]
    pub enum Sensor {
        /// CPU load, percent.
        CpuLoad = 0,
        /// Memory in use, percent.
        MemoryLoad = 1,
        /// Highest ACPI thermal zone, °C (often unavailable on desktops).
        Temperature = 2,
    }

    /// Read a sensor (`sensors.read`).
    pub fn sensor(s: Sensor) -> Option<f32> {
        let v = unsafe { ember_sensor(s as i32) };
        v.is_finite().then_some(v)
    }

    /// Colour of the screen at normalised `(x, y)` from a ~64 px downscaled capture (`screen.read`).
    pub fn screen_sample(x: f32, y: f32) -> Option<Rgb> {
        let v = unsafe { ember_screen_sample(x, y) };
        (v >= 0).then(|| Rgb::from_u32(v as u32))
    }

    /// Read a value from the plugin's private storage (`storage`).
    pub fn storage_get(key: &str) -> Option<String> {
        let mut buf = vec![0u8; 64 * 1024];
        let n =
            unsafe { ember_storage_get(key.as_ptr(), key.len() as i32, buf.as_mut_ptr(), buf.len() as i32) };
        (n >= 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
    }

    /// Store a value (`storage`; 64 KiB total quota). Returns the host error code on failure.
    pub fn storage_set(key: &str, value: &str) -> Result<(), i32> {
        let r =
            unsafe { ember_storage_set(key.as_ptr(), key.len() as i32, value.as_ptr(), value.len() as i32) };
        if r == 0 { Ok(()) } else { Err(r) }
    }
}

#[doc(hidden)]
pub mod __glue {
    use super::*;
    use std::cell::RefCell;

    pub trait DynEffect {
        fn render(&mut self, f: &Frame, out: &mut [Rgb]);
        fn animated(&self) -> bool;
    }
    impl<T: Effect> DynEffect for T {
        fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
            Effect::render(self, f, out)
        }
        fn animated(&self) -> bool {
            Effect::animated(self)
        }
    }

    thread_local! {
        static INSTANCES: RefCell<Vec<Option<Box<dyn DynEffect>>>> = const { RefCell::new(Vec::new()) };
    }

    pub fn alloc(n: i32) -> i32 {
        // 8-byte aligned, intentionally leaked: the host allocates a few long-lived buffers.
        let words = (n.max(0) as usize).div_ceil(8).max(1);
        let v: Vec<u64> = vec![0; words];
        let p = v.as_ptr() as i32;
        std::mem::forget(v);
        p
    }

    /// # Safety
    /// `ptr` must point to `words` valid u32s (guaranteed by the host).
    pub unsafe fn params(ptr: i32, words: i32) -> Params {
        let s = unsafe { std::slice::from_raw_parts(ptr as *const u32, words.max(0) as usize) };
        Params::from_words(s.to_vec())
    }

    pub fn store(e: Box<dyn DynEffect>) -> i32 {
        INSTANCES.with(|i| {
            let mut v = i.borrow_mut();
            if let Some(slot) = v.iter().position(Option::is_none) {
                v[slot] = Some(e);
                slot as i32
            } else {
                v.push(Some(e));
                v.len() as i32 - 1
            }
        })
    }

    /// # Safety
    /// Pointers come from `alloc` and hold `n` positions / `n` RGB triples.
    pub unsafe fn render(h: i32, t: f32, dt: f32, pos: i32, n: i32, out: i32) {
        let n = n.max(0) as usize;
        let positions = unsafe { std::slice::from_raw_parts(pos as *const [f32; 2], n) };
        let out = unsafe { std::slice::from_raw_parts_mut(out as *mut Rgb, n) };
        INSTANCES.with(|i| {
            if let Some(Some(e)) = i.borrow_mut().get_mut(h as usize) {
                e.render(&Frame { t, dt, positions }, out);
            }
        });
    }

    pub fn animated(h: i32) -> i32 {
        INSTANCES.with(|i| {
            i.borrow()
                .get(h as usize)
                .and_then(|e| e.as_ref())
                .map_or(1, |e| e.animated() as i32)
        })
    }

    pub fn destroy(h: i32) {
        INSTANCES.with(|i| {
            if let Some(slot) = i.borrow_mut().get_mut(h as usize) {
                *slot = None;
            }
        });
    }
}

/// Generate the WebAssembly exports for your effects, in the same order as `effects` in
/// `ember-plugin.json`.
#[macro_export]
macro_rules! ember_plugin {
    ($($effect:ty),+ $(,)?) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ember_abi_version() -> i32 { $crate::ABI_VERSION }

        #[unsafe(no_mangle)]
        pub extern "C" fn ember_alloc(n: i32) -> i32 { $crate::__glue::alloc(n) }

        #[unsafe(no_mangle)]
        pub extern "C" fn ember_effect_create(index: i32, params: i32, words: i32) -> i32 {
            let p = unsafe { $crate::__glue::params(params, words) };
            let makers: &[fn(&$crate::Params) -> Box<dyn $crate::__glue::DynEffect>] = &[
                $(|p| Box::new(<$effect as $crate::Effect>::new(p))),+
            ];
            match makers.get(index as usize) {
                Some(make) => $crate::__glue::store(make(&p)),
                None => -1,
            }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn ember_effect_render(h: i32, t: f32, dt: f32, pos: i32, n: i32, out: i32) {
            unsafe { $crate::__glue::render(h, t, dt, pos, n, out) }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn ember_effect_animated(h: i32) -> i32 { $crate::__glue::animated(h) }

        #[unsafe(no_mangle)]
        pub extern "C" fn ember_effect_destroy(h: i32) { $crate::__glue::destroy(h) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_decode() {
        let mut w = vec![0u32; PARAM_STRIDE * 3];
        w[0] = 1.5f32.to_bits();
        w[PARAM_STRIDE] = 0xFF8000;
        w[2 * PARAM_STRIDE] = 2;
        w[2 * PARAM_STRIDE + 1] = 0x0000FF;
        w[2 * PARAM_STRIDE + 2] = 0x00FF00;
        let p = Params::from_words(w);
        assert_eq!(p.float(0), 1.5);
        assert_eq!(p.color(1), Rgb::new(255, 128, 0));
        assert_eq!(p.palette(2), vec![Rgb::new(0, 0, 255), Rgb::new(0, 255, 0)]);
        assert_eq!(p.float(9), 0.0, "out of range reads are zero, not a panic");
    }

    #[test]
    fn rgb_layout_matches_host_buffer() {
        assert_eq!(std::mem::size_of::<Rgb>(), 3);
        assert_eq!(std::mem::align_of::<Rgb>(), 1);
    }

    #[test]
    fn host_calls_are_safe_without_permissions() {
        assert!(host::sensor(host::Sensor::CpuLoad).is_none());
        assert!(host::audio_bands().is_none());
        assert!(host::storage_set("k", "v").is_err());
    }
}
