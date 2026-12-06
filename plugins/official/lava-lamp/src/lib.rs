//! Lava Lamp — soft blobs that drift, merge and split (metaballs).
use embersync_plugin_sdk::{util::*, *};

struct LavaLamp {
    blob: Rgb,
    background: Rgb,
    speed: f32,
    count: usize,
}

impl Effect for LavaLamp {
    fn new(p: &Params) -> Self {
        Self {
            blob: p.color(0),
            background: p.color(1),
            speed: p.float(2),
            count: p.float(3).clamp(1.0, 8.0) as usize,
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let t = f.t * self.speed * 0.35;
        let mut blobs = [(0.0f32, 0.0f32, 0.0f32); 8];
        for (i, b) in blobs.iter_mut().enumerate().take(self.count) {
            let k = i as u32 * 3;
            let (fx, fy) = (0.5 + rand01(k) * 0.8, 0.4 + rand01(k + 1) * 0.6);
            let ph = rand01(k + 2) * std::f32::consts::TAU;
            *b = (
                0.5 + 0.42 * (t * fx + ph).sin(),
                0.5 + 0.45 * (t * fy + ph * 1.7).sin(),
                0.11 + 0.05 * rand01(k + 7),
            );
        }
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let field: f32 = blobs[..self.count]
                .iter()
                .map(|&(bx, by, r)| r * r / ((x - bx).powi(2) + (y - by).powi(2) + 1e-4))
                .sum();
            let body = smoothstep(0.7, 1.3, field);
            let glow = (field * 0.25).min(0.35);
            *o = self.background.lerp(self.blob, body.max(glow));
        }
    }
}

ember_plugin!(LavaLamp);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<LavaLamp>(
            &ParamsBuilder::default()
                .color(0xff3000)
                .color(0x200040)
                .float(1.0)
                .float(5.0)
                .build(),
        );
    }
}
