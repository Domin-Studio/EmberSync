//! Screen Mood — your lighting follows the colours on your screen.
use embersync_plugin_sdk::{host, *};

struct ScreenMood {
    zones: bool,
    saturation: f32,
    smoothing: f32,
    state: Vec<[f32; 3]>,
}

fn boost(c: Rgb, s: f32) -> [f32; 3] {
    let (r, g, b) = (c.r as f32, c.g as f32, c.b as f32);
    let grey = (r + g + b) / 3.0;
    [
        grey + (r - grey) * s,
        grey + (g - grey) * s,
        grey + (b - grey) * s,
    ]
}

impl Effect for ScreenMood {
    fn new(p: &Params) -> Self {
        Self {
            zones: p.choice(0) == 1,
            saturation: p.float(1).clamp(0.0, 2.0),
            smoothing: p.float(2).clamp(0.0, 0.95),
            state: Vec::new(),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        if host::screen_sample(0.5, 0.5).is_none() {
            // No screen access: a calm breathing white so the effect is visibly waiting.
            out.fill(Rgb::WHITE.scale(0.1 + 0.06 * (f.t * 1.2).sin()));
            return;
        }
        self.state.resize(out.len(), [0.0; 3]);
        let average = (!self.zones).then(|| {
            let mut acc = [0.0f32; 3];
            let mut n = 0.0f32;
            for gy in 0..3 {
                for gx in 0..5 {
                    if let Some(c) = host::screen_sample((gx as f32 + 0.5) / 5.0, (gy as f32 + 0.5) / 3.0) {
                        acc = [acc[0] + c.r as f32, acc[1] + c.g as f32, acc[2] + c.b as f32];
                        n += 1.0;
                    }
                }
            }
            Rgb::new(
                (acc[0] / n.max(1.0)) as u8,
                (acc[1] / n.max(1.0)) as u8,
                (acc[2] / n.max(1.0)) as u8,
            )
        });
        let keep = self.smoothing;
        for ((o, &[x, y]), s) in out.iter_mut().zip(f.positions).zip(&mut self.state) {
            let target = average
                .or_else(|| host::screen_sample(x, y))
                .unwrap_or(Rgb::BLACK);
            let t = boost(target, self.saturation);
            for k in 0..3 {
                s[k] = s[k] * keep + t[k] * (1.0 - keep);
            }
            *o = Rgb::new(
                s[0].clamp(0.0, 255.0) as u8,
                s[1].clamp(0.0, 255.0) as u8,
                s[2].clamp(0.0, 255.0) as u8,
            );
        }
    }
}

ember_plugin!(ScreenMood);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively_without_screen() {
        assert_lively::<ScreenMood>(&ParamsBuilder::default().choice(0).float(1.2).float(0.6).build());
    }
    #[test]
    fn saturation_boost_keeps_grey() {
        assert_eq!(boost(Rgb::new(100, 100, 100), 2.0), [100.0; 3]);
    }
}
