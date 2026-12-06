//! Beat Ripple — every bass hit sends a ring of colour out from the centre.
use embersync_plugin_sdk::{host, *};

struct Ring {
    born: f32,
    color: Rgb,
}

struct BeatRipple {
    palette: Vec<Rgb>,
    sensitivity: f32,
    speed: f32,
    rings: Vec<Ring>,
    avg: f32,
    last_beat: f32,
    hue: f32,
}

const RING_LIFE: f32 = 1.6;

impl Effect for BeatRipple {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            sensitivity: p.float(1).clamp(0.2, 3.0),
            speed: p.float(2).clamp(0.2, 3.0),
            rings: Vec::with_capacity(8),
            avg: 0.0,
            last_beat: -1.0,
            hue: 0.0,
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let Some(bands) = host::audio_bands() else {
            // No audio (permission not granted or no device): a slow breath so it's clearly idle.
            let v = 0.15 + 0.1 * (f.t * 1.2).sin();
            out.fill(sample_palette(&self.palette, 0.0).scale(v));
            return;
        };
        let bass = (bands[0] + bands[1] + bands[2]) / 3.0 * self.sensitivity;
        let onset = bass > self.avg * 1.35 + 0.08 && f.t - self.last_beat > 0.18;
        self.avg += (bass - self.avg) * (f.dt * 4.0).min(1.0);
        if onset {
            self.last_beat = f.t;
            self.hue += 0.17;
            if self.rings.len() == 8 {
                self.rings.remove(0);
            }
            self.rings.push(Ring {
                born: f.t,
                color: sample_palette(&self.palette, self.hue),
            });
        }
        self.rings.retain(|r| f.t - r.born < RING_LIFE);
        let base = sample_palette(&self.palette, self.hue).scale(0.04 + bass.min(1.0) * 0.12);
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
            let mut c = base;
            for r in &self.rings {
                let age = f.t - r.born;
                let radius = age * self.speed * 0.6;
                let v = (-((d - radius) / 0.06).powi(2)).exp() * (1.0 - age / RING_LIFE);
                c = c.saturating_add(r.color.scale(v));
            }
            *o = c;
        }
    }
}

ember_plugin!(BeatRipple);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively_without_audio() {
        assert_lively::<BeatRipple>(
            &ParamsBuilder::default()
                .palette(&[0xff0040, 0x2040ff])
                .float(1.0)
                .float(1.0)
                .build(),
        );
    }
}
