//! Ocean — shimmering underwater caustics over a deep-water gradient.
use embersync_plugin_sdk::{util::*, *};

struct Ocean {
    deep: Rgb,
    light: Rgb,
    speed: f32,
}

impl Effect for Ocean {
    fn new(p: &Params) -> Self {
        Self {
            deep: p.color(0),
            light: p.color(1),
            speed: p.float(2),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let t = f.t * self.speed;
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            // Two drifting noise layers; their ridges form the bright caustic web.
            let a = fbm(x * 3.0 + t * 0.21, y * 3.0 - t * 0.13, 3);
            let b = fbm(x * 3.3 - t * 0.17 + 7.0, y * 2.7 + t * 0.19, 3);
            let ridge = 1.0 - ((a - b).abs() * 6.0).min(1.0);
            let caustic = ridge * ridge * ridge;
            let depth = 1.0 - y * 0.45;
            let base = self.deep.scale(0.45 + 0.35 * depth);
            *o = base.lerp(self.light, caustic * depth);
        }
    }
}

ember_plugin!(Ocean);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Ocean>(
            &ParamsBuilder::default()
                .color(0x002a7a)
                .color(0xbfe9ff)
                .float(1.0)
                .build(),
        );
    }
}
