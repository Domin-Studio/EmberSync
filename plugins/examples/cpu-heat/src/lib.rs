//! CPU Heat — colour follows CPU load; LEDs further right light up as load rises (a bar meter).
//! Demonstrates the `sensors.read` permission.
use embersync_plugin_sdk::host::{self, Sensor};
use embersync_plugin_sdk::*;

struct CpuHeat {
    cool: Rgb,
    hot: Rgb,
    load: f32,
    warned: bool,
}

impl Effect for CpuHeat {
    fn new(p: &Params) -> Self {
        Self {
            cool: p.color(0),
            hot: p.color(1),
            load: 0.0,
            warned: false,
        }
    }
    fn render(&mut self, f: &Frame, out: &mut [Rgb]) {
        match host::sensor(Sensor::CpuLoad) {
            Some(v) => self.load += (v / 100.0 - self.load) * (f.dt * 3.0).min(1.0),
            None if !self.warned => {
                host::log(
                    host::Level::Warn,
                    "CPU load unavailable (is 'sensors.read' granted?)",
                );
                self.warned = true;
            }
            None => {}
        }
        let color = self.cool.lerp(self.hot, self.load);
        for (o, p) in out.iter_mut().zip(f.positions) {
            *o = if p[0] <= self.load.max(0.02) {
                color
            } else {
                color.scale(0.08)
            };
        }
    }
}

ember_plugin!(CpuHeat);
