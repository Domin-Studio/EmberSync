//! Police Lights — alternating double flashes, side to side or the whole layout.
use embersync_plugin_sdk::*;

struct PoliceLights {
    a: Rgb,
    b: Rgb,
    speed: f32,
    split: bool,
}

/// Double flash: on, off, on, off within the first half of a half-cycle.
fn double_flash(p: f32) -> bool {
    (0.0..0.12).contains(&p) || (0.2..0.32).contains(&p)
}

impl Effect for PoliceLights {
    fn new(p: &Params) -> Self {
        Self {
            a: p.color(0),
            b: p.color(1),
            speed: p.float(2).max(0.05),
            split: p.choice(3) == 0,
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let cycle = (f.t * self.speed * 1.5).rem_euclid(1.0);
        let (first, p) = if cycle < 0.5 {
            (true, cycle * 2.0)
        } else {
            (false, cycle * 2.0 - 1.0)
        };
        let on = double_flash(p);
        for (o, &[x, _]) in out.iter_mut().zip(f.positions) {
            *o = if self.split {
                let left = x < 0.5;
                match (on, left == first) {
                    (true, true) => {
                        if left {
                            self.a
                        } else {
                            self.b
                        }
                    }
                    _ => Rgb::BLACK,
                }
            } else if on {
                if first { self.a } else { self.b }
            } else {
                Rgb::BLACK
            };
        }
    }
}

ember_plugin!(PoliceLights);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively() {
        assert_lively::<PoliceLights>(
            &ParamsBuilder::default()
                .color(0xff0000)
                .color(0x0030ff)
                .float(1.0)
                .choice(0)
                .build(),
        );
        assert_lively::<PoliceLights>(
            &ParamsBuilder::default()
                .color(0xff0000)
                .color(0x0030ff)
                .float(1.0)
                .choice(1)
                .build(),
        );
    }
}
