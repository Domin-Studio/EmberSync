//! Aurora — layered curtains of colour drifting across the whole layout.
use embersync_plugin_sdk::*;

struct Aurora {
    palette: Vec<Rgb>,
    speed: f32,
    intensity: f32,
}

/// Sum of a few travelling sine waves: smooth, organic, never repeating exactly.
fn curtain(x: f32, y: f32, t: f32) -> f32 {
    let a = (x * 4.0 - t * 1.1).sin() * 0.45
        + (x * 9.0 + t * 1.7 + y * 3.0).sin() * 0.35
        + (x * 2.0 + t * 0.6).cos() * 0.2;
    a * 0.5 + 0.5
}

impl Effect for Aurora {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            speed: p.float(1),
            intensity: p.float(2),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let t = f.t * self.speed;
        for (o, pos) in out.iter_mut().zip(f.positions) {
            let w = curtain(pos[0], pos[1], t);
            // Hue travels across the layout and through time; brightness ripples with the curtain.
            let hue_pos = pos[0] * 0.6 + w * 0.4 + t * 0.12;
            let glow = (0.25 + 0.75 * w * w) * self.intensity;
            *o = sample_palette(&self.palette, hue_pos).scale(glow);
        }
    }
}

ember_plugin!(Aurora);
