//! Plugin overhead benchmark: render cost and memory with 0/1/5/10 plugin effect instances.
//!
//! Usage: cargo run --release -p embersync-plugin --example bench_plugins -- <plugin.emberplugin>
use embersync_core::config::PluginSettings;
use embersync_core::effect::EffectSpec;
use embersync_engine::effects::{BuiltinFactory, Effect, EffectFactory, RenderCtx};
use embersync_engine::inputs::InputFrame;
use embersync_engine::plugins::PluginHost;
use embersync_plugin::host::WasmPluginHost;
use embersync_plugin::install::{InstallSource, install};
use embersync_plugin::package::validate_plugin_package;
use std::time::Instant;

const LEDS: usize = 300;
const FRAMES: usize = 600;

fn time_frames(effects: &mut [Box<dyn Effect>]) -> f64 {
    let pos: Vec<[f32; 2]> = (0..LEDS)
        .map(|i| [i as f32 / LEDS as f32, (i % 7) as f32 / 7.0])
        .collect();
    let inputs = InputFrame::default();
    let mut out = vec![embersync_core::Rgb::BLACK; LEDS];
    let t0 = Instant::now();
    for f in 0..FRAMES {
        let ctx = RenderCtx {
            t: f as f32 / 30.0,
            dt: 1.0 / 30.0,
            positions: &pos,
            inputs: &inputs,
        };
        for e in effects.iter_mut() {
            e.render(&ctx, &mut out);
        }
    }
    t0.elapsed().as_secs_f64() * 1e6 / FRAMES as f64
}

fn main() {
    let pkg = std::env::args().nth(1).expect("path to a .emberplugin");
    let bytes = std::fs::read(&pkg).expect("read package");
    let v = validate_plugin_package(&bytes, embersync_core::APP_VERSION).expect("valid package");
    let dir = std::env::temp_dir().join(format!("es-bench-{}", std::process::id()));
    install(&dir, &v, InstallSource::Developer, embersync_core::APP_VERSION).expect("install");
    let id = v.manifest.id.clone();
    let effect = format!("plugin:{id}/{}", v.manifest.effects[0].id);
    let mut settings = PluginSettings::default();
    settings.enabled.insert(id.clone(), true);
    settings
        .granted
        .insert(id.clone(), v.manifest.permissions.clone());
    let mut host = WasmPluginHost::new(dir.clone());
    let t0 = Instant::now();
    host.reload(&settings);
    println!(
        "plugin load (validate + compile): {:.2} ms",
        t0.elapsed().as_secs_f64() * 1e3
    );
    let mut builtin: Vec<Box<dyn Effect>> = vec![
        BuiltinFactory::default()
            .create(&EffectSpec::new("builtin:rainbow_wave"))
            .unwrap(),
    ];
    println!("{LEDS} LEDs, {FRAMES} frames each");
    println!(
        "  built-in rainbow wave only:        {:8.1} µs/frame",
        time_frames(&mut builtin)
    );
    for n in [1usize, 5, 10] {
        let t0 = Instant::now();
        let mut fx: Vec<Box<dyn Effect>> = (0..n)
            .map(|_| host.create(&EffectSpec::new(&effect)).expect("create"))
            .collect();
        let create_ms = t0.elapsed().as_secs_f64() * 1e3 / n as f64;
        let us = time_frames(&mut fx);
        println!(
            "  {n:2} plugin effect instance(s):      {us:8.1} µs/frame  ({:.1} µs per instance, {create_ms:.2} ms to instantiate each)",
            us / n as f64
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}
