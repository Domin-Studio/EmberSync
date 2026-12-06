//! Built-in effects. Each is a small struct with a `render` that is allocation-free.

use super::{Effect, EffectFactory, Params, RenderCtx, project};
use embersync_core::Rgb;
use embersync_core::color::sample_palette;
use embersync_core::effect::{
    EffectDescriptor, EffectSpec, InputSource, ParamDescriptor, ParamKind, ParamValue,
};

fn float(key: &str, label: &str, min: f32, max: f32, default: f32) -> ParamDescriptor {
    ParamDescriptor {
        key: key.into(),
        label: label.into(),
        kind: ParamKind::Float {
            min,
            max,
            step: (max - min) / 100.0,
        },
        default: ParamValue::Float(default),
    }
}
fn color(key: &str, label: &str, default: Rgb) -> ParamDescriptor {
    ParamDescriptor {
        key: key.into(),
        label: label.into(),
        kind: ParamKind::Color,
        default: ParamValue::Color(default),
    }
}
fn palette(default: &[Rgb]) -> ParamDescriptor {
    ParamDescriptor {
        key: "palette".into(),
        label: "Colours".into(),
        kind: ParamKind::Palette { max_colors: 8 },
        default: ParamValue::Palette(default.to_vec()),
    }
}
fn choice(key: &str, label: &str, opts: &[(&str, &str)], default: &str) -> ParamDescriptor {
    ParamDescriptor {
        key: key.into(),
        label: label.into(),
        kind: ParamKind::Choice {
            options: opts.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect(),
        },
        default: ParamValue::Choice(default.into()),
    }
}
fn direction() -> ParamDescriptor {
    choice(
        "direction",
        "Direction",
        &[
            ("right", "Left → right"),
            ("left", "Right → left"),
            ("down", "Top → bottom"),
            ("up", "Bottom → top"),
            ("out", "Centre → out"),
            ("in", "Outside → in"),
        ],
        "right",
    )
}
fn speed(default: f32) -> ParamDescriptor {
    float("speed", "Speed", 0.0, 5.0, default)
}

const EMBER: [Rgb; 3] = [Rgb::EMBER_CYAN, Rgb::EMBER_PURPLE, Rgb::EMBER_MAGENTA];

fn desc(
    id: &str,
    name: &str,
    cat: &str,
    about: &str,
    params: Vec<ParamDescriptor>,
    inputs: Vec<InputSource>,
) -> EffectDescriptor {
    EffectDescriptor {
        id: format!("builtin:{id}"),
        name: name.into(),
        description: about.into(),
        category: cat.into(),
        params,
        inputs,
    }
}

pub fn builtin_descriptors() -> Vec<EffectDescriptor> {
    vec![
        desc(
            "static",
            "Static colour",
            "Basic",
            "One colour everywhere. Sent once — zero CPU while idle.",
            vec![color("color", "Colour", Rgb::EMBER_CYAN)],
            vec![],
        ),
        desc(
            "gradient",
            "Gradient",
            "Basic",
            "A fixed gradient across your layout.",
            vec![palette(&EMBER), direction()],
            vec![],
        ),
        desc(
            "breathing",
            "Breathing",
            "Basic",
            "Slowly fades a colour in and out.",
            vec![
                color("color", "Colour", Rgb::EMBER_PURPLE),
                speed(0.5),
                float("min", "Minimum brightness", 0.0, 1.0, 0.05),
            ],
            vec![],
        ),
        desc(
            "color_cycle",
            "Colour cycle",
            "Basic",
            "All devices smoothly cycle through a palette together.",
            vec![palette(&EMBER), speed(0.3)],
            vec![],
        ),
        desc(
            "rainbow",
            "Rainbow",
            "Rainbow",
            "Whole-system hue rotation.",
            vec![speed(0.5), float("saturation", "Saturation", 0.0, 1.0, 1.0)],
            vec![],
        ),
        desc(
            "rainbow_wave",
            "Rainbow wave",
            "Rainbow",
            "A rainbow that flows across every device on the canvas.",
            vec![
                speed(0.5),
                direction(),
                float("scale", "Wave width", 0.1, 4.0, 1.0),
            ],
            vec![],
        ),
        desc(
            "wave",
            "Colour wave",
            "Waves",
            "Palette colours travelling across the layout.",
            vec![
                palette(&EMBER),
                speed(0.5),
                direction(),
                float("scale", "Wave width", 0.1, 4.0, 1.0),
            ],
            vec![],
        ),
        desc(
            "comet",
            "Comet",
            "Waves",
            "A bright head with a fading tail sweeping across devices.",
            vec![
                color("color", "Colour", Rgb::EMBER_CYAN),
                color("background", "Background", Rgb::BLACK),
                speed(0.6),
                direction(),
                float("length", "Tail length", 0.02, 1.0, 0.25),
            ],
            vec![],
        ),
        desc(
            "twinkle",
            "Twinkle",
            "Ambient",
            "Random LEDs sparkle and fade.",
            vec![
                palette(&EMBER),
                float("density", "Density", 0.0, 1.0, 0.3),
                speed(1.0),
                color("background", "Background", Rgb::new(4, 2, 10)),
            ],
            vec![],
        ),
        desc(
            "fire",
            "Fire",
            "Ambient",
            "Flickering flames rising up your layout.",
            vec![float("intensity", "Intensity", 0.0, 1.0, 0.7), speed(1.0)],
            vec![],
        ),
        desc(
            "audio_spectrum",
            "Audio spectrum",
            "Audio",
            "Frequency bands mapped across the layout, reacting to what you hear.",
            vec![
                palette(&EMBER),
                float("sensitivity", "Sensitivity", 0.1, 4.0, 1.0),
                direction(),
            ],
            vec![InputSource::Audio],
        ),
        desc(
            "audio_pulse",
            "Audio pulse",
            "Audio",
            "Everything pulses with the music's energy.",
            vec![
                color("color", "Colour", Rgb::EMBER_MAGENTA),
                float("sensitivity", "Sensitivity", 0.1, 4.0, 1.0),
                float("bass_only", "Bass focus", 0.0, 1.0, 0.6),
            ],
            vec![InputSource::Audio],
        ),
        desc(
            "screen_ambience",
            "Screen ambience",
            "Screen",
            "Devices take the colours of the matching area of your main screen.",
            vec![
                float("saturation", "Saturation boost", 0.5, 2.0, 1.2),
                float("smoothing", "Smoothing", 0.0, 0.95, 0.6),
            ],
            vec![InputSource::Screen],
        ),
        desc(
            "sensor",
            "Temperature / load",
            "System",
            "Colour follows CPU load, memory use or temperature.",
            vec![
                choice(
                    "sensor",
                    "Sensor",
                    &[
                        ("cpu_load", "CPU load"),
                        ("mem_load", "Memory use"),
                        ("cpu_temp", "CPU / system temperature"),
                    ],
                    "cpu_load",
                ),
                color("low", "Low colour", Rgb::new(0, 200, 255)),
                color("high", "High colour", Rgb::new(255, 30, 30)),
                float("min", "Low value", 0.0, 120.0, 0.0),
                float("max", "High value", 1.0, 120.0, 100.0),
            ],
            vec![InputSource::Sensors],
        ),
    ]
}

pub struct BuiltinFactory {
    descs: Vec<EffectDescriptor>,
}

impl Default for BuiltinFactory {
    fn default() -> Self {
        Self {
            descs: builtin_descriptors(),
        }
    }
}

impl EffectFactory for BuiltinFactory {
    fn descriptors(&self) -> Vec<EffectDescriptor> {
        self.descs.clone()
    }

    fn create(&self, spec: &EffectSpec) -> Option<Box<dyn Effect>> {
        let d = self.descs.iter().find(|d| d.id == spec.effect)?;
        let p = Params {
            desc: &d.params,
            spec,
        };
        let name = spec.effect.strip_prefix("builtin:")?;
        Some(match name {
            "static" => Box::new(Static(p.color("color"))),
            "gradient" => Box::new(Gradient {
                palette: p.palette("palette"),
                dir: p.choice("direction"),
            }),
            "breathing" => Box::new(Breathing {
                color: p.color("color"),
                speed: p.f("speed"),
                min: p.f("min"),
            }),
            "color_cycle" => Box::new(ColorCycle {
                palette: p.palette("palette"),
                speed: p.f("speed"),
            }),
            "rainbow" => Box::new(Rainbow {
                speed: p.f("speed"),
                sat: p.f("saturation"),
            }),
            "rainbow_wave" => Box::new(RainbowWave {
                speed: p.f("speed"),
                dir: p.choice("direction"),
                scale: p.f("scale"),
            }),
            "wave" => Box::new(Wave {
                palette: p.palette("palette"),
                speed: p.f("speed"),
                dir: p.choice("direction"),
                scale: p.f("scale"),
            }),
            "comet" => Box::new(Comet {
                color: p.color("color"),
                bg: p.color("background"),
                speed: p.f("speed"),
                dir: p.choice("direction"),
                len: p.f("length"),
            }),
            "twinkle" => Box::new(Twinkle {
                palette: p.palette("palette"),
                density: p.f("density"),
                speed: p.f("speed"),
                bg: p.color("background"),
                levels: Vec::new(),
                colors: Vec::new(),
                rng: 0x9E37_79B9_7F4A_7C15,
            }),
            "fire" => Box::new(Fire {
                intensity: p.f("intensity"),
                speed: p.f("speed"),
            }),
            "audio_spectrum" => Box::new(AudioSpectrum {
                palette: p.palette("palette"),
                sens: p.f("sensitivity"),
                dir: p.choice("direction"),
            }),
            "audio_pulse" => Box::new(AudioPulse {
                color: p.color("color"),
                sens: p.f("sensitivity"),
                bass: p.f("bass_only"),
                smooth: 0.0,
            }),
            "screen_ambience" => Box::new(ScreenAmbience {
                sat: p.f("saturation"),
                smoothing: p.f("smoothing"),
                prev: Vec::new(),
            }),
            "sensor" => Box::new(Sensor {
                sensor: p.choice("sensor"),
                low: p.color("low"),
                high: p.color("high"),
                min: p.f("min"),
                max: p.f("max"),
                value: None,
            }),
            _ => return None,
        })
    }
}

struct Static(Rgb);
impl Effect for Static {
    fn render(&mut self, _: &RenderCtx<'_>, out: &mut [Rgb]) {
        out.fill(self.0);
    }
    fn animated(&self) -> bool {
        false
    }
}

struct Gradient {
    palette: Vec<Rgb>,
    dir: String,
}
impl Effect for Gradient {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        for (o, p) in out.iter_mut().zip(c.positions) {
            *o = sample_palette(&self.palette, project(&self.dir, *p), false);
        }
    }
    fn animated(&self) -> bool {
        false
    }
}

struct Breathing {
    color: Rgb,
    speed: f32,
    min: f32,
}
impl Effect for Breathing {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let phase = (c.t * self.speed * std::f32::consts::TAU).sin() * 0.5 + 0.5;
        let v = self.min + (1.0 - self.min) * phase * phase; // perceptual ease
        out.fill(self.color.scale(v));
    }
}

struct ColorCycle {
    palette: Vec<Rgb>,
    speed: f32,
}
impl Effect for ColorCycle {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        out.fill(sample_palette(&self.palette, c.t * self.speed * 0.25, true));
    }
}

struct Rainbow {
    speed: f32,
    sat: f32,
}
impl Effect for Rainbow {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        out.fill(Rgb::from_hsv(c.t * self.speed * 90.0, self.sat, 1.0));
    }
}

struct RainbowWave {
    speed: f32,
    dir: String,
    scale: f32,
}
impl Effect for RainbowWave {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let base = c.t * self.speed * 120.0;
        let k = 360.0 / self.scale.max(0.05);
        for (o, p) in out.iter_mut().zip(c.positions) {
            *o = Rgb::from_hsv(project(&self.dir, *p) * k - base, 1.0, 1.0);
        }
    }
}

struct Wave {
    palette: Vec<Rgb>,
    speed: f32,
    dir: String,
    scale: f32,
}
impl Effect for Wave {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let s = self.scale.max(0.05);
        for (o, p) in out.iter_mut().zip(c.positions) {
            *o = sample_palette(
                &self.palette,
                project(&self.dir, *p) / s - c.t * self.speed * 0.5,
                true,
            );
        }
    }
}

struct Comet {
    color: Rgb,
    bg: Rgb,
    speed: f32,
    dir: String,
    len: f32,
}
impl Effect for Comet {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let span = 1.0 + self.len;
        let head = (c.t * self.speed * 0.5).rem_euclid(span);
        for (o, p) in out.iter_mut().zip(c.positions) {
            let d = head - project(&self.dir, *p);
            let a = if d >= 0.0 && d <= self.len {
                1.0 - d / self.len.max(0.001)
            } else {
                0.0
            };
            *o = self.bg.lerp(self.color, a * a);
        }
    }
}

struct Twinkle {
    palette: Vec<Rgb>,
    density: f32,
    speed: f32,
    bg: Rgb,
    levels: Vec<f32>,
    colors: Vec<Rgb>,
    rng: u64,
}
impl Twinkle {
    fn next(&mut self) -> f32 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }
}
impl Effect for Twinkle {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        if self.levels.len() != out.len() {
            self.levels = vec![0.0; out.len()];
            self.colors = vec![Rgb::BLACK; out.len()];
        }
        let decay = (c.dt * self.speed * 1.5).min(1.0);
        let spawn = self.density * c.dt * self.speed * 0.8;
        for i in 0..out.len() {
            self.levels[i] = (self.levels[i] - decay).max(0.0);
            if self.levels[i] == 0.0 && self.next() < spawn {
                self.levels[i] = 1.0;
                let t = self.next();
                self.colors[i] = sample_palette(&self.palette, t, true);
            }
            out[i] = self.bg.lerp(self.colors[i], self.levels[i]);
        }
    }
}

struct Fire {
    intensity: f32,
    speed: f32,
}
#[inline]
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}
#[inline]
fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (xf, yf) = (x - x.floor(), y - y.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let a = hash(xi, yi) + (hash(xi + 1, yi) - hash(xi, yi)) * s(xf);
    let b = hash(xi, yi + 1) + (hash(xi + 1, yi + 1) - hash(xi, yi + 1)) * s(xf);
    a + (b - a) * s(yf)
}
impl Effect for Fire {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let t = c.t * self.speed;
        for (o, p) in out.iter_mut().zip(c.positions) {
            let height = p[1]; // 1.0 = bottom
            let n = noise(p[0] * 8.0, p[1] * 6.0 + t * 3.0) * 0.6 + noise(p[0] * 17.0, t * 5.0) * 0.4;
            let heat = (height * 1.2 * self.intensity + n * 0.6 - 0.35).clamp(0.0, 1.0);
            *o = if heat < 0.5 {
                Rgb::new(0, 0, 0).lerp(Rgb::new(220, 30, 0), heat * 2.0)
            } else {
                Rgb::new(220, 30, 0).lerp(Rgb::new(255, 200, 40), (heat - 0.5) * 2.0)
            };
        }
    }
}

struct AudioSpectrum {
    palette: Vec<Rgb>,
    sens: f32,
    dir: String,
}
impl Effect for AudioSpectrum {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let bands = &c.inputs.audio.bands;
        let n = bands.len();
        for (o, p) in out.iter_mut().zip(c.positions) {
            let x = project(&self.dir, *p).clamp(0.0, 0.999);
            let f = x * (n - 1) as f32;
            let i = f as usize;
            let v = bands[i] + (bands[(i + 1).min(n - 1)] - bands[i]) * (f - i as f32);
            let v = (v * self.sens).clamp(0.0, 1.0);
            *o = sample_palette(&self.palette, x, false).scale(v);
        }
    }
}

struct AudioPulse {
    color: Rgb,
    sens: f32,
    bass: f32,
    smooth: f32,
}
impl Effect for AudioPulse {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let a = &c.inputs.audio;
        let bass = a.bands[..4].iter().sum::<f32>() / 4.0;
        let target = ((bass * self.bass + a.level * (1.0 - self.bass)) * self.sens).clamp(0.0, 1.0);
        // Fast attack, slow release.
        self.smooth = if target > self.smooth {
            target
        } else {
            self.smooth + (target - self.smooth) * (c.dt * 6.0).min(1.0)
        };
        out.fill(self.color.scale(self.smooth));
    }
}

struct ScreenAmbience {
    sat: f32,
    smoothing: f32,
    prev: Vec<Rgb>,
}
impl Effect for ScreenAmbience {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let s = &c.inputs.screen;
        if self.prev.len() != out.len() {
            self.prev = vec![Rgb::BLACK; out.len()];
        }
        if s.width == 0 || s.height == 0 || s.pixels.len() < s.width as usize * s.height as usize {
            out.copy_from_slice(&self.prev);
            return;
        }
        let (w, h) = (s.width as usize, s.height as usize);
        for (i, (o, p)) in out.iter_mut().zip(c.positions).enumerate() {
            let x = ((p[0].clamp(0.0, 1.0) * w as f32) as usize).min(w - 1);
            let y = ((p[1].clamp(0.0, 1.0) * h as f32) as usize).min(h - 1);
            let px = s.pixels[y * w + x];
            let (hh, ss, vv) = px.to_hsv();
            let boosted = Rgb::from_hsv(hh, (ss * self.sat).min(1.0), vv);
            let v = self.prev[i].lerp(boosted, 1.0 - self.smoothing);
            self.prev[i] = v;
            *o = v;
        }
    }
}

struct Sensor {
    sensor: String,
    low: Rgb,
    high: Rgb,
    min: f32,
    max: f32,
    value: Option<f32>,
}
impl Effect for Sensor {
    fn render(&mut self, c: &RenderCtx<'_>, out: &mut [Rgb]) {
        let s = &c.inputs.sensors;
        let v = match self.sensor.as_str() {
            "mem_load" => s.mem_load,
            "cpu_temp" => s.cpu_temp,
            _ => s.cpu_load,
        };
        if let Some(v) = v {
            // Smooth so the colour glides instead of jumping once per sensor sample.
            let cur = self.value.unwrap_or(v);
            self.value = Some(cur + (v - cur) * (c.dt * 2.0).min(1.0));
        }
        let t = self
            .value
            .map(|v| (v - self.min) / (self.max - self.min).max(0.001))
            .unwrap_or(0.0);
        out.fill(self.low.lerp(self.high, t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::InputFrame;

    fn run(id: &str, n: usize, t: f32) -> Vec<Rgb> {
        let f = BuiltinFactory::default();
        let mut e = f.create(&EffectSpec::new(id)).unwrap_or_else(|| panic!("{id}"));
        let pos: Vec<[f32; 2]> = (0..n).map(|i| [i as f32 / n as f32, 0.5]).collect();
        let inputs = InputFrame::default();
        let mut out = vec![Rgb::BLACK; n];
        e.render(
            &RenderCtx {
                t,
                dt: 1.0 / 30.0,
                positions: &pos,
                inputs: &inputs,
            },
            &mut out,
        );
        out
    }

    #[test]
    fn every_builtin_renders_without_panicking() {
        for d in builtin_descriptors() {
            for n in [0, 1, 7, 500] {
                let out = run(&d.id, n, 1.234);
                assert_eq!(out.len(), n);
            }
        }
    }

    #[test]
    fn static_is_not_animated_and_fills() {
        let f = BuiltinFactory::default();
        let spec = EffectSpec::new("builtin:static").with("color", ParamValue::Color(Rgb::new(1, 2, 3)));
        let mut e = f.create(&spec).unwrap();
        assert!(!e.animated());
        let mut out = [Rgb::BLACK; 4];
        e.render(
            &RenderCtx {
                t: 0.0,
                dt: 0.0,
                positions: &[[0.0; 2]; 4],
                inputs: &InputFrame::default(),
            },
            &mut out,
        );
        assert_eq!(out, [Rgb::new(1, 2, 3); 4]);
    }

    #[test]
    fn rainbow_wave_varies_across_canvas_and_time() {
        let a = run("builtin:rainbow_wave", 10, 0.0);
        assert_ne!(a[0], a[5]);
        let b = run("builtin:rainbow_wave", 10, 0.5);
        assert_ne!(a[0], b[0]);
    }

    #[test]
    fn invalid_params_fall_back_to_defaults() {
        let f = BuiltinFactory::default();
        let spec = EffectSpec::new("builtin:breathing")
            .with("speed", ParamValue::Color(Rgb::WHITE)) // wrong type
            .with("min", ParamValue::Float(f32::NAN)); // invalid
        assert!(f.create(&spec).is_some());
        assert!(f.create(&EffectSpec::new("builtin:nope")).is_none());
        assert!(f.create(&EffectSpec::new("plugin:x/y")).is_none());
    }

    #[test]
    fn descriptor_ids_unique() {
        let d = builtin_descriptors();
        let mut ids: Vec<_> = d.iter().map(|d| d.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), d.len());
    }
}
