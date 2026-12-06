//! Fireworks — colourful bursts that bloom, sag and fade.
use embersync_plugin_sdk::{util::*, *};

struct Fireworks {
    palette: Vec<Rgb>,
    rate: f32,
    size: f32,
}

const LIFE: f32 = 1.8;

impl Effect for Fireworks {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            rate: p.float(1).clamp(0.1, 5.0),
            size: p.float(2).clamp(0.1, 1.0),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        out.fill(Rgb::BLACK);
        let first = ((f.t - LIFE) * self.rate).floor().max(0.0) as u32;
        let last = (f.t * self.rate).floor() as u32;
        for n in first..=last {
            let born = (n as f32 + rand01(n * 9) * 0.6) / self.rate;
            let age = f.t - born;
            if !(0.0..LIFE).contains(&age) {
                continue;
            }
            let (cx, cy) = (
                0.1 + rand01(n * 9 + 1) * 0.8,
                0.15 + rand01(n * 9 + 2) * 0.5 + age * age * 0.06,
            );
            let radius = self.size * 0.45 * (1.0 - (-age * 3.0).exp());
            let fade = (1.0 - age / LIFE).powi(2);
            let color = sample_palette(&self.palette, rand01(n * 9 + 3));
            for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                let ring = (-((d - radius) / 0.05).powi(2)).exp();
                let core = (-(d / 0.04).powi(2)).exp() * (-age * 6.0).exp();
                let v = (ring + core) * fade;
                if v > 0.01 {
                    *o = o.saturating_add(color.lerp(Rgb::WHITE, core * 0.8).scale(v));
                }
            }
        }
    }
}

ember_plugin!(Fireworks);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Fireworks>(
            &ParamsBuilder::default()
                .palette(&[0xff2020, 0x2060ff, 0xffffff])
                .float(1.0)
                .float(0.6)
                .build(),
        );
    }
}
