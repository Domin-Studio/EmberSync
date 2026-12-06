//! Candlelight — warm, gently flickering flame light.
use embersync_plugin_sdk::{util::*, *};

struct Candlelight {
    flame: Rgb,
    flicker: f32,
    speed: f32,
}

const EMBER: Rgb = Rgb::new(255, 50, 0);

impl Effect for Candlelight {
    fn new(p: &Params) -> Self {
        Self {
            flame: p.color(0),
            flicker: p.float(1).clamp(0.0, 1.0),
            speed: p.float(2),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let t = f.t * self.speed;
        // A shared slow "draught" plus fast local flicker per LED.
        let draught = fbm(t * 0.7, 3.1, 2);
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let local = fbm(t * 4.0 + x * 3.0, y * 3.0 + 11.0, 3);
            let n = draught * 0.5 + local * 0.5;
            let level = 1.0 - self.flicker * (1.0 - n) * 1.3;
            *o = self
                .flame
                .lerp(EMBER, (1.0 - n) * 0.6)
                .scale(level.clamp(0.15, 1.0));
        }
    }
}

ember_plugin!(Candlelight);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Candlelight>(
            &ParamsBuilder::default()
                .color(0xff8a2b)
                .float(0.6)
                .float(1.0)
                .build(),
        );
    }
}
