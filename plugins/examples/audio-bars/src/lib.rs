//! Audio Bars — vertical equaliser bars across the layout. Demonstrates `audio.read`.
use embersync_plugin_sdk::host;
use embersync_plugin_sdk::*;

struct Bars {
    palette: Vec<Rgb>,
    gain: f32,
    peaks: [f32; 16],
}

impl Effect for Bars {
    fn new(p: &Params) -> Self {
        Self {
            palette: p.palette(0),
            gain: p.float(1),
            peaks: [0.0; 16],
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let bands = host::audio_bands().unwrap_or([0.0; 16]);
        for (pk, b) in self.peaks.iter_mut().zip(bands) {
            *pk = (b * self.gain).max(*pk - f.dt * 1.5).clamp(0.0, 1.0);
        }
        for (o, p) in out.iter_mut().zip(f.positions) {
            let band = ((p[0] * 16.0) as usize).min(15);
            let level = self.peaks[band];
            let lit = (1.0 - p[1]) <= level || level > 0.98;
            *o = if lit {
                sample_palette(&self.palette, p[0] * 0.999)
            } else {
                Rgb::BLACK
            };
        }
    }
}

ember_plugin!(Bars);
