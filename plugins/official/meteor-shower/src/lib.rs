//! Meteor Shower — bright heads with fading tails streaking across the layout.
use embersync_plugin_sdk::{util::*, *};

struct MeteorShower {
    color: Rgb,
    speed: f32,
    count: u32,
    trail: f32,
}

const DIR: (f32, f32) = (0.983, 0.184); // normalised (1.6, 0.3): shallow diagonal

impl Effect for MeteorShower {
    fn new(p: &Params) -> Self {
        Self {
            color: p.color(0),
            speed: p.float(1),
            count: p.float(2).clamp(1.0, 12.0) as u32,
            trail: p.float(3).clamp(0.05, 1.0),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        out.fill(Rgb::BLACK);
        for i in 0..self.count {
            let rate = 0.35 + rand01(i * 11) * 0.4;
            let cycle = f.t * self.speed * rate + rand01(i * 11 + 1) * 4.0;
            let n = cycle.floor() as u32;
            let prog = fract(cycle);
            let y0 = rand01(n.wrapping_mul(31).wrapping_add(i)) * 0.9 - 0.1;
            let head = (-0.3 + prog * 1.6 * (1.0 + self.trail), y0 + prog * 0.3);
            for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
                let (dx, dy) = (x - head.0, y - head.1);
                let along = dx * DIR.0 + dy * DIR.1;
                if along > 0.03 || along < -self.trail {
                    continue;
                }
                let perp = dx * DIR.1 - dy * DIR.0;
                let width = (-(perp / 0.05).powi(2)).exp();
                let tail = (1.0 + along / self.trail).max(0.0).powf(1.6);
                let at_head = smoothstep(-0.04, 0.0, along);
                let c = self.color.lerp(Rgb::WHITE, at_head * 0.7).scale(tail * width);
                *o = o.saturating_add(c);
            }
        }
    }
}

ember_plugin!(MeteorShower);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<MeteorShower>(
            &ParamsBuilder::default()
                .color(0x6fa8ff)
                .float(1.0)
                .float(6.0)
                .float(0.4)
                .build(),
        );
    }
}
