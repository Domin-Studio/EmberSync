//! Matrix Rain — falling code streams with bright leading glyphs.
use embersync_plugin_sdk::{util::*, *};

struct MatrixRain {
    color: Rgb,
    speed: f32,
    columns: f32,
    length: f32,
}

impl Effect for MatrixRain {
    fn new(p: &Params) -> Self {
        Self {
            color: p.color(0),
            speed: p.float(1),
            columns: p.float(2).clamp(4.0, 64.0),
            length: p.float(3).clamp(0.1, 1.0),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let col = (x * self.columns).floor() as u32;
            let rate = 0.25 + rand01(col * 7) * 0.5;
            let cycle = f.t * self.speed * rate + rand01(col * 7 + 3) * 3.0;
            let head = fract(cycle) * (1.4 + self.length) - 0.2;
            let behind = head - y;
            // Faint flicker everywhere so the "code" is never fully dark.
            let cell = (y * 24.0).floor() as u32;
            let flicker = rand01(col * 131 + cell * 17 + (f.t * 6.0) as u32) * 0.06;
            let v = if (0.0..self.length).contains(&behind) {
                (1.0 - behind / self.length).powi(2)
            } else {
                0.0
            };
            let c = self.color.scale(v.max(flicker));
            *o = if (0.0..0.035).contains(&behind) {
                c.lerp(Rgb::WHITE, 0.65)
            } else {
                c
            };
        }
    }
}

ember_plugin!(MatrixRain);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<MatrixRain>(
            &ParamsBuilder::default()
                .color(0x00ff46)
                .float(1.0)
                .float(24.0)
                .float(0.4)
                .build(),
        );
    }
}
