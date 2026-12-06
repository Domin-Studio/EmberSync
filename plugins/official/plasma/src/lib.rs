//! Plasma — the classic demoscene plasma: interfering sine fields mapped through a palette.
use embersync_plugin_sdk::*;

struct Plasma {
    palette: Vec<Rgb>,
    speed: f32,
    scale: f32,
}

impl Effect for Plasma {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            speed: p.float(1),
            scale: p.float(2).max(0.1),
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let t = f.t * self.speed;
        let s = self.scale * 6.0;
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let (cx, cy) = (x - 0.5 + 0.3 * (t * 0.31).sin(), y - 0.5 + 0.3 * (t * 0.23).cos());
            let v = (x * s + t).sin()
                + (y * s * 0.8 - t * 1.1).sin()
                + ((x + y) * s * 0.6 + t * 0.7).sin()
                + ((cx * cx + cy * cy).sqrt() * s * 1.4 - t * 1.5).sin();
            *o = sample_palette(&self.palette, v * 0.125 + 0.5 + t * 0.05);
        }
    }
}

ember_plugin!(Plasma);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<Plasma>(
            &ParamsBuilder::default()
                .palette(&[0xff0040, 0x2040ff, 0xffffff])
                .float(1.0)
                .float(1.0)
                .build(),
        );
    }
}
