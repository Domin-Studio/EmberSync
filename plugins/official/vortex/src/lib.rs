//! Vortex — spiral arms of colour rotating around the centre of the layout.
use embersync_plugin_sdk::*;

struct Vortex {
    palette: Vec<Rgb>,
    speed: f32,
    arms: f32,
    twist: f32,
}

impl Effect for Vortex {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            speed: p.float(1),
            arms: p.float(2).clamp(1.0, 8.0).round(),
            twist: p.float(3),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let (dx, dy) = (x - 0.5, y - 0.5);
            let r = (dx * dx + dy * dy).sqrt();
            let a = dy.atan2(dx) / std::f32::consts::TAU;
            let v = a * self.arms + r * self.twist * 4.0 - f.t * self.speed * 0.5;
            let band = (v * std::f32::consts::TAU).cos() * 0.5 + 0.5;
            *o = sample_palette(&self.palette, v / self.arms).scale(0.25 + 0.75 * band);
        }
    }
}

ember_plugin!(Vortex);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Vortex>(
            &ParamsBuilder::default()
                .palette(&[0xff0040, 0x2040ff])
                .float(1.0)
                .float(3.0)
                .float(1.0)
                .build(),
        );
    }
}
