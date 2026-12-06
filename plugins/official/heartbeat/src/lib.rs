//! Heartbeat — a lub-dub pulse that radiates out from the centre of the layout.
use embersync_plugin_sdk::*;

struct Heartbeat {
    color: Rgb,
    bpm: f32,
    spread: f32,
}

fn pulse(x: f32) -> f32 {
    let g = |c: f32, w: f32| (-((x - c) / w).powi(2)).exp();
    g(0.0, 0.035) + 0.65 * g(0.17, 0.035)
}

impl Effect for Heartbeat {
    fn new(p: &Params) -> Self {
        Self {
            color: p.color(0),
            bpm: p.float(1).clamp(30.0, 200.0),
            spread: p.float(2).clamp(0.0, 1.0),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let beat = f.t * self.bpm / 60.0;
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
            let phase = (beat - d * self.spread * 0.6).rem_euclid(1.0);
            // Wrap so the pulse is continuous across beat boundaries.
            let v = pulse(phase).max(pulse(phase - 1.0));
            let fade = 1.0 - d * self.spread * 0.8;
            *o = self.color.scale(0.06 + 0.94 * v.min(1.0) * fade);
        }
    }
}

ember_plugin!(Heartbeat);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Heartbeat>(
            &ParamsBuilder::default()
                .color(0xff0020)
                .float(72.0)
                .float(0.6)
                .build(),
        );
    }
}
