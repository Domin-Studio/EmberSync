use super::*;
use crate::install::{InstallSource, install};
use crate::manifest::tests::sample;
use crate::package::tests::GOOD_WAT;
use crate::package::{build_package, validate_plugin_package};
use embersync_engine::inputs::InputFrame;

/// Replace the render function body of the good module.
fn wat_with_render(body: &str, extra_imports: &str) -> Vec<u8> {
    let start = GOOD_WAT.find("(func (export \"ember_effect_render\")").unwrap();
    let head = &GOOD_WAT[..start];
    let src = format!(
        "{}{}\n(func (export \"ember_effect_render\") (param $h i32) (param $t f32) (param $dt f32) (param $pos i32) (param $n i32) (param $out i32) {} ))",
        head.replacen("(module", &format!("(module {extra_imports}"), 1),
        "",
        body
    );
    wat::parse_str(src).unwrap()
}

fn setup(
    wasm: Vec<u8>,
    perms: &[&str],
    grant: &[&str],
) -> (tempfile::TempDir, WasmPluginHost, PluginSettings) {
    let dir = tempfile::tempdir().unwrap();
    let mut m = sample();
    m.permissions = perms.iter().map(|s| s.to_string()).collect();
    let mut files = std::collections::BTreeMap::new();
    files.insert("plugin.wasm".to_string(), wasm);
    let v = validate_plugin_package(&build_package(m, &files).unwrap(), "0.1.0").unwrap();
    install(dir.path(), &v, InstallSource::Developer, "0.1.0").unwrap();
    let mut settings = PluginSettings::default();
    settings.enabled.insert("io.github.alice.aurora".into(), true);
    settings.granted.insert(
        "io.github.alice.aurora".into(),
        grant.iter().map(|s| s.to_string()).collect(),
    );
    let mut host = WasmPluginHost::new(dir.path().to_path_buf()).with_app_version("0.1.0");
    host.reload(&settings);
    (dir, host, settings)
}

const FX: &str = "plugin:io.github.alice.aurora/aurora";

fn render_once(e: &mut Box<dyn Effect>, n: usize, inputs: &InputFrame) -> Vec<Rgb> {
    let pos = vec![[0.5f32, 0.5f32]; n];
    let mut out = vec![Rgb::new(1, 1, 1); n];
    e.render(
        &RenderCtx {
            t: 0.0,
            dt: 0.016,
            positions: &pos,
            inputs,
        },
        &mut out,
    );
    out
}

#[test]
fn good_plugin_loads_and_renders() {
    let (_d, host, settings) = setup(
        crate::package::tests::good_wasm(),
        &["effects.register"],
        &["effects.register"],
    );
    assert_eq!(host.descriptors().len(), 1);
    let s = host.summaries(&settings);
    assert!(s[0].loaded, "{:?}", s[0].error);
    let mut e = host.create(&EffectSpec::new(FX)).expect("create");
    let out = render_once(&mut e, 5, &InputFrame::default());
    assert_eq!(out, vec![Rgb::new(255, 0, 0); 5]);
    assert!(
        host.log("io.github.alice.aurora")
            .iter()
            .any(|l| l.contains("loaded"))
    );
}

#[test]
fn disabled_or_ungranted_plugins_do_not_run() {
    let (_d, mut host, mut settings) = setup(crate::package::tests::good_wasm(), &["effects.register"], &[]);
    assert!(host.descriptors().is_empty());
    assert!(
        host.summaries(&settings)[0]
            .error
            .as_deref()
            .unwrap()
            .contains("not granted")
    );
    settings
        .granted
        .insert("io.github.alice.aurora".into(), vec!["effects.register".into()]);
    settings.enabled.insert("io.github.alice.aurora".into(), false);
    host.reload(&settings);
    assert!(host.create(&EffectSpec::new(FX)).is_none());
}

#[test]
fn infinite_loop_is_stopped_by_fuel() {
    let wasm = wat_with_render("(loop $forever (br $forever))", "");
    let (_d, host, settings) = setup(wasm, &["effects.register"], &["effects.register"]);
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    let t0 = Instant::now();
    let out = render_once(&mut e, 10, &InputFrame::default());
    assert!(t0.elapsed() < Duration::from_secs(2), "fuel must bound the call");
    assert_eq!(out, vec![Rgb::BLACK; 10]);
    // Further frames are skipped cheaply.
    assert_eq!(
        render_once(&mut e, 10, &InputFrame::default()),
        vec![Rgb::BLACK; 10]
    );
    assert!(
        host.log("io.github.alice.aurora")
            .iter()
            .any(|l| l.contains("CPU budget"))
    );
    // Repeated crashes disable the plugin.
    for _ in 0..5 {
        if let Some(mut e) = host.create(&EffectSpec::new(FX)) {
            render_once(&mut e, 1, &InputFrame::default());
        }
    }
    assert!(host.create(&EffectSpec::new(FX)).is_none());
    assert!(
        host.summaries(&settings)[0]
            .error
            .as_deref()
            .unwrap()
            .contains("crashes")
    );
    assert!(host.descriptors().is_empty());
}

#[test]
fn trap_and_memory_bomb_are_contained() {
    let (_d, host, _) = setup(
        wat_with_render("unreachable", ""),
        &["effects.register"],
        &["effects.register"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(
        render_once(&mut e, 3, &InputFrame::default()),
        vec![Rgb::BLACK; 3]
    );

    // Try to grow memory by 1 GiB.
    let (_d, host, _) = setup(
        wat_with_render("(drop (memory.grow (i32.const 16384)))", ""),
        &["effects.register"],
        &["effects.register"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(
        render_once(&mut e, 3, &InputFrame::default()),
        vec![Rgb::BLACK; 3]
    );
    assert!(
        host.log("io.github.alice.aurora")
            .iter()
            .any(|l| l.contains("crashed"))
    );
}

#[test]
fn sensor_access_requires_granted_permission() {
    // Writes 200 to the red byte when sensor(0) is a number, 0 when it is NaN (denied).
    let body = r#"(local $v f32)
        (local.set $v (call $sensor (i32.const 0)))
        (i32.store8 (local.get $out)
            (select (i32.const 200) (i32.const 0) (f32.eq (local.get $v) (local.get $v))))"#;
    let imp = r#"(import "ember" "sensor" (func $sensor (param i32) (result f32)))"#;
    let mut inputs = InputFrame::default();
    inputs.sensors.cpu_load = Some(42.0);

    // Requested but not granted → denied.
    let (_d, host, _) = setup(
        wat_with_render(body, imp),
        &["effects.register", "sensors.read"],
        &["effects.register"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(render_once(&mut e, 1, &inputs)[0].r, 0);

    // Granted → allowed.
    let (_d, host, _) = setup(
        wat_with_render(body, imp),
        &["effects.register", "sensors.read"],
        &["effects.register", "sensors.read"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(render_once(&mut e, 1, &inputs)[0].r, 200);

    // Granted by the user but NOT requested in the manifest → still denied.
    let (_d, host, _) = setup(
        wat_with_render(body, imp),
        &["effects.register"],
        &["effects.register", "sensors.read"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(render_once(&mut e, 1, &inputs)[0].r, 0);
}

#[test]
fn storage_denied_without_permission() {
    // Writes (storage_set result + 10) into red: -1 (denied) → 9, 0 (ok) → 10.
    let body = r#"(i32.store8 (local.get $out)
        (i32.add (i32.const 10) (call $set (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 1))))"#;
    let imp = r#"(import "ember" "storage_set" (func $set (param i32 i32 i32 i32) (result i32)))"#;
    let (_d, host, _) = setup(
        wat_with_render(body, imp),
        &["effects.register"],
        &["effects.register"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(render_once(&mut e, 1, &InputFrame::default())[0].r, 9);
    let (d, host, _) = setup(
        wat_with_render(body, imp),
        &["effects.register", "storage"],
        &["effects.register", "storage"],
    );
    let mut e = host.create(&EffectSpec::new(FX)).unwrap();
    assert_eq!(render_once(&mut e, 1, &InputFrame::default())[0].r, 10);
    drop(e); // flushes storage
    assert!(
        data_dir(d.path(), "io.github.alice.aurora")
            .join("storage.json")
            .exists()
    );
}

#[test]
fn params_encoding_layout() {
    let params = vec![
        ParamDescriptor {
            key: "a".into(),
            label: "A".into(),
            kind: ParamKind::Float {
                min: 0.0,
                max: 2.0,
                step: 0.1,
            },
            default: ParamValue::Float(1.0),
        },
        ParamDescriptor {
            key: "c".into(),
            label: "C".into(),
            kind: ParamKind::Color,
            default: ParamValue::Color(Rgb::new(1, 2, 3)),
        },
        ParamDescriptor {
            key: "p".into(),
            label: "P".into(),
            kind: ParamKind::Palette { max_colors: 8 },
            default: ParamValue::Palette(vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)]),
        },
    ];
    let spec = EffectSpec::new("x").with("a", ParamValue::Float(9.0)); // clamped to 2.0
    let b = encode_params(&params, &spec);
    let w = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(b.len(), 3 * PARAM_STRIDE * 4);
    assert_eq!(f32::from_bits(w(0)), 2.0);
    assert_eq!(w(PARAM_STRIDE), 0x010203);
    assert_eq!(w(2 * PARAM_STRIDE), 2);
    assert_eq!(w(2 * PARAM_STRIDE + 1), 0xFF0000);
}
