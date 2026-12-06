//! System Monitor — CPU and memory load as glowing bars across your layout.
use embersync_plugin_sdk::{host, util::*, *};

struct SystemMonitor {
    low: Rgb,
    high: Rgb,
    layout: usize,
    cpu: f32,
    mem: f32,
}

impl SystemMonitor {
    fn bar(&self, x: f32, load: f32, t: f32) -> Rgb {
        let color = self.low.lerp(self.high, load);
        let lit = smoothstep(load + 0.02, load - 0.02, x);
        // A soft shimmer travelling along the filled part keeps the meter readable as "live".
        let shimmer = 0.85 + 0.15 * ((x * 12.0 - t * 3.0).sin() * 0.5 + 0.5);
        color.scale(0.07 + 0.93 * lit * shimmer)
    }
}

impl Effect for SystemMonitor {
    fn new(p: &Params) -> Self {
        Self {
            low: p.color(0),
            high: p.color(1),
            layout: p.choice(2),
            cpu: 0.0,
            mem: 0.0,
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        let k = (f.dt * 3.0).min(1.0);
        let cpu = host::sensor(host::Sensor::CpuLoad);
        let mem = host::sensor(host::Sensor::MemoryLoad);
        if cpu.is_none() && mem.is_none() {
            // No data (permission not granted): a slow scanning line means "waiting".
            let pos = (f.t * 0.4).rem_euclid(1.0);
            for (o, &[x, _]) in out.iter_mut().zip(f.positions) {
                *o = self.low.scale(0.05 + 0.5 * (-((x - pos) / 0.06).powi(2)).exp());
            }
            return;
        }
        self.cpu += (cpu.unwrap_or(0.0) / 100.0 - self.cpu) * k;
        self.mem += (mem.unwrap_or(0.0) / 100.0 - self.mem) * k;
        for (o, &[x, y]) in out.iter_mut().zip(f.positions) {
            let load = match self.layout {
                1 => self.cpu,
                2 => self.mem,
                _ if y < 0.5 => self.cpu,
                _ => self.mem,
            };
            *o = self.bar(x, load.clamp(0.0, 1.0), f.t);
        }
    }
}

ember_plugin!(SystemMonitor);

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_plugin_sdk::testing::*;
    #[test]
    fn lively_without_sensors() {
        assert_lively::<SystemMonitor>(
            &ParamsBuilder::default()
                .color(0x2060ff)
                .color(0xff2020)
                .choice(0)
                .build(),
        );
    }
    #[test]
    fn bar_fills_from_the_left() {
        let m = SystemMonitor::new(
            &ParamsBuilder::default()
                .color(0x0000ff)
                .color(0xff0000)
                .choice(0)
                .build(),
        );
        assert!(m.bar(0.1, 0.5, 0.0).b > 100);
        assert!(m.bar(0.9, 0.5, 0.0).b < 40);
    }
}
