//! Live effect thumbnails: the real built-in effect code rendered on a small LED grid inside the
//! UI process. Only runs while a page showing previews is visible.

use embersync_core::Rgb;
use embersync_core::effect::EffectSpec;
use embersync_engine::effects::{BuiltinFactory, Effect, EffectFactory, RenderCtx};
use embersync_engine::inputs::InputFrame;
use std::collections::HashMap;
use std::time::Instant;

struct Slot {
    key: String,
    effect: Box<dyn Effect>,
    out: Vec<Rgb>,
    last_t: f32,
}

pub struct Previews {
    factory: BuiltinFactory,
    slots: HashMap<String, Slot>,
    grids: HashMap<(usize, usize), Vec<[f32; 2]>>,
    inputs: InputFrame,
    start: Instant,
}

impl Default for Previews {
    fn default() -> Self {
        Self {
            factory: BuiltinFactory::default(),
            slots: HashMap::new(),
            grids: HashMap::new(),
            inputs: InputFrame::default(),
            start: Instant::now(),
        }
    }
}

impl Previews {
    /// Synthetic inputs so audio/screen/sensor effects animate in their thumbnails.
    fn update_inputs(&mut self, t: f32) {
        let a = &mut self.inputs.audio;
        for (i, b) in a.bands.iter_mut().enumerate() {
            let beat = ((t * 2.2).sin() * 0.5 + 0.5).powi(3);
            let shape = 1.0 - i as f32 / 20.0;
            *b = (shape * (0.35 + 0.65 * beat) * (0.75 + 0.25 * (t * 3.0 + i as f32).sin())).clamp(0.0, 1.0);
        }
        a.level = a.bands[2];
        let s = &mut self.inputs.screen;
        if s.width == 0 {
            s.width = 16;
            s.height = 9;
        }
        s.pixels.clear();
        for y in 0..9 {
            for x in 0..16 {
                s.pixels.push(Rgb::from_hsv(
                    x as f32 * 12.0 + t * 40.0 + y as f32 * 8.0,
                    0.85,
                    0.9,
                ));
            }
        }
        self.inputs.sensors.cpu_load = Some(50.0 + 45.0 * (t * 0.7).sin());
        self.inputs.sensors.mem_load = Some(60.0);
        self.inputs.sensors.cpu_temp = Some(55.0 + 20.0 * (t * 0.5).sin());
    }

    /// Render `spec` on a `cols`×`rows` grid; `id` distinguishes multiple previews of one effect.
    pub fn render(&mut self, id: &str, spec: &EffectSpec, cols: usize, rows: usize) -> Option<&[Rgb]> {
        let t = self.start.elapsed().as_secs_f32();
        self.update_inputs(t);
        let key = serde_json::to_string(spec).unwrap_or_default();
        let n = cols * rows;
        let grid = self.grids.entry((cols, rows)).or_insert_with(|| {
            (0..n)
                .map(|i| {
                    [
                        ((i % cols) as f32 + 0.5) / cols as f32,
                        ((i / cols) as f32 + 0.5) / rows as f32,
                    ]
                })
                .collect()
        });
        let rebuild = self
            .slots
            .get(id)
            .is_none_or(|s| s.key != key || s.out.len() != n);
        if rebuild {
            let effect = self.factory.create(spec)?;
            self.slots.insert(
                id.to_string(),
                Slot {
                    key,
                    effect,
                    out: vec![Rgb::BLACK; n],
                    last_t: t,
                },
            );
        }
        let slot = self.slots.get_mut(id)?;
        let dt = (t - slot.last_t).clamp(0.0, 0.1);
        slot.last_t = t;
        let ctx = RenderCtx {
            t,
            dt,
            positions: grid,
            inputs: &self.inputs,
        };
        slot.effect.render(&ctx, &mut slot.out);
        Some(&slot.out)
    }
}
