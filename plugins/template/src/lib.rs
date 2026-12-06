//! My EmberSync plugin. Rename things, then: `ember-dev pack` → `my-ember-plugin.emberplugin`.
use embersync_plugin_sdk::*;

struct MyEffect {
    color: Rgb,
    speed: f32,
}

impl Effect for MyEffect {
    fn new(p: &Params) -> Self {
        // Parameter indices follow the order in ember-plugin.json.
        Self { color: p.color(0), speed: p.float(1) }
    }

    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        for (o, pos) in out.iter_mut().zip(f.positions) {
            let wave = ((pos[0] * 6.0 - f.t * self.speed).sin() * 0.5 + 0.5).powi(2);
            *o = self.color.scale(wave);
        }
    }
}

ember_plugin!(MyEffect);
