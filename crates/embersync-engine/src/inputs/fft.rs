//! Tiny allocation-free radix-2 FFT and log-band spectrum analyser (no external DSP dependency).

pub const BANDS: usize = 16;
pub const FFT_SIZE: usize = 1024;

pub struct SpectrumAnalyzer {
    re: Vec<f32>,
    im: Vec<f32>,
    window: Vec<f32>,
    twiddle: Vec<(f32, f32)>,
    band_edges: [usize; BANDS + 1],
    /// Slowly decaying global peak magnitude used as 0 dB reference.
    peak: f32,
}

impl SpectrumAnalyzer {
    pub fn new(sample_rate: u32) -> Self {
        let n = FFT_SIZE;
        let window = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
            .collect();
        let twiddle = (0..n / 2)
            .map(|k| {
                let a = -std::f32::consts::TAU * k as f32 / n as f32;
                (a.cos(), a.sin())
            })
            .collect();
        // Log-spaced bands 40 Hz .. 16 kHz.
        let mut band_edges = [0usize; BANDS + 1];
        let (lo, hi) = (40f32, 16_000f32.min(sample_rate as f32 / 2.0));
        for (i, e) in band_edges.iter_mut().enumerate() {
            let f = lo * (hi / lo).powf(i as f32 / BANDS as f32);
            *e = ((f / sample_rate as f32 * n as f32) as usize).clamp(1, n / 2 - 1);
        }
        for i in 1..=BANDS {
            if band_edges[i] <= band_edges[i - 1] {
                band_edges[i] = (band_edges[i - 1] + 1).min(n / 2);
            }
        }
        Self {
            re: vec![0.0; n],
            im: vec![0.0; n],
            window,
            twiddle,
            band_edges,
            peak: 1.0,
        }
    }

    fn fft(&mut self) {
        let n = FFT_SIZE;
        // Bit reversal.
        let mut j = 0;
        for i in 1..n {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                self.re.swap(i, j);
                self.im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = self.twiddle[k * step];
                    let (a, b) = (start + k, start + k + len / 2);
                    let xr = self.re[b] * wr - self.im[b] * wi;
                    let xi = self.re[b] * wi + self.im[b] * wr;
                    self.re[b] = self.re[a] - xr;
                    self.im[b] = self.im[a] - xi;
                    self.re[a] += xr;
                    self.im[a] += xi;
                }
            }
            len <<= 1;
        }
    }

    /// Analyse exactly `FFT_SIZE` mono samples. Returns (level, bands) normalised with adaptive peaks.
    pub fn analyze(&mut self, samples: &[f32]) -> (f32, [f32; BANDS]) {
        debug_assert_eq!(samples.len(), FFT_SIZE);
        let mut rms = 0.0;
        for i in 0..FFT_SIZE {
            let s = samples.get(i).copied().unwrap_or(0.0);
            rms += s * s;
            self.re[i] = s * self.window[i];
            self.im[i] = 0.0;
        }
        let level = ((rms / FFT_SIZE as f32).sqrt() * 3.0).min(1.0);
        self.fft();
        let mut mags = [0f32; BANDS];
        for (b, m) in mags.iter_mut().enumerate() {
            let (lo, hi) = (
                self.band_edges[b],
                self.band_edges[b + 1].max(self.band_edges[b] + 1),
            );
            for k in lo..hi {
                *m = m.max((self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt());
            }
        }
        // One adaptive reference for all bands keeps their relative levels; a floor stops silence
        // from being amplified into noise.
        let frame_max = mags.iter().copied().fold(0.0, f32::max);
        self.peak = (self.peak * 0.995).max(frame_max).max(2.0);
        let mut bands = [0f32; BANDS];
        for (b, m) in bands.iter_mut().zip(mags) {
            // 48 dB of range mapped to 0..=1.
            let db = 20.0 * (m.max(1e-9) / self.peak).log10();
            *b = ((db + 48.0) / 48.0).clamp(0.0, 1.0);
        }
        (level, bands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_lands_in_expected_band() {
        let sr = 48_000;
        let mut a = SpectrumAnalyzer::new(sr);
        let tone = |f: f32| -> Vec<f32> {
            (0..FFT_SIZE)
                .map(|i| (std::f32::consts::TAU * f * i as f32 / sr as f32).sin() * 0.8)
                .collect()
        };
        let (_, low) = a.analyze(&tone(60.0));
        let (_, high) = a.analyze(&tone(8000.0));
        let argmax = |b: &[f32; BANDS]| b.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap().0;
        assert!(argmax(&low) <= 2, "{low:?}");
        assert!(argmax(&high) >= 11, "{high:?}");
    }

    #[test]
    fn silence_is_dark() {
        let mut a = SpectrumAnalyzer::new(44_100);
        let (level, bands) = a.analyze(&[0.0; FFT_SIZE]);
        assert_eq!(level, 0.0);
        assert!(bands.iter().all(|b| *b == 0.0));
    }
}
