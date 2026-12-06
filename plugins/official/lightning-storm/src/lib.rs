//! Lightning Storm — a dark, cloudy sky lit by sudden, flickering strikes.
use embersync_plugin_sdk::{util::*, *};

struct LightningStorm {
    sky: Rgb,
    flash: Rgb,
    per_minute: f32,
}

impl LightningStorm {
    /// Flash intensity and strike position at time `t`.
    fn strike(&self, t: f32) -> (f32, f32) {
        let slot_len = 60.0 / self.per_minute;
        let mut best = (0.0f32, 0.5f32);
        // The current slot and the previous one (a strike can outlast its slot).
        for back in 0..2 {
            let n = (t / slot_len).floor() as i64 - back;
            if n < 0 {
                continue;
            }
            let seed = n as u32;
            let at = n as f32 * slot_len + rand01(seed * 5) * slot_len * 0.7;
            let age = t - at;
            if !(0.0..1.2).contains(&age) {
                continue;
            }
            let mut v = 0.0;
            for k in 0..3u32 {
                let w = 0.4 + 0.6 * rand01(seed * 5 + 1 + k);
                v += w * (-((age - k as f32 * 0.11) / 0.03).powi(2)).exp();
            }
            v += 0.35 * (-age * 4.0).exp(); // afterglow
            if v > best.0 {
                best = (v.min(1.0), rand01(seed * 5 + 4));
            }
        }
        best
    }
}

impl Effect for LightningStorm {
    fn new(p: &Params) -> Self {
        Self {
            sky: p.color(0),
            flash: p.color(1),
            per_minute: p.float(2).clamp(2.0, 120.0),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let (v, sx) = self.strike(f.t);
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let cloud = fbm(x * 2.5 + f.t * 0.05, y * 2.5, 3);
            let sky = self.sky.scale(0.4 + 0.6 * cloud);
            let near = (-((x - sx) / 0.3).powi(2)).exp() * 0.75 + 0.25;
            *o = sky.lerp(self.flash, v * near * (0.6 + 0.4 * cloud));
        }
    }
}

ember_plugin!(LightningStorm);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<LightningStorm>(
            &ParamsBuilder::default()
                .color(0x0a1030)
                .color(0xe0e8ff)
                .float(20.0)
                .build(),
        );
    }
    #[test]
    fn strikes_happen() {
        let e = LightningStorm::new(
            &ParamsBuilder::default()
                .color(0)
                .color(0xffffff)
                .float(30.0)
                .build(),
        );
        assert!((0..600).any(|i| e.strike(i as f32 / 30.0).0 > 0.5));
    }
}
