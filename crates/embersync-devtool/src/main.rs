//! `ember-dev` — the EmberSync plugin/theme developer tool.
//!
//! ```text
//! ember-dev new <dir> [--id io.github.you.fx] [--name "My FX"]   create a plugin project
//! ember-dev build [dir]                                           cargo build --release --target wasm32-unknown-unknown
//! ember-dev pack [dir] [-o out]                                   plugin → .emberplugin, theme folder → .embertheme
//! ember-dev validate <file.emberplugin | dir | theme.json | file.embertheme>
//! ember-dev install-dev [dir]                                     copy into %APPDATA%\EmberSync\plugins\dev\<id>
//! ```

use embersync_plugin::manifest::{MANIFEST_FILE, Manifest};
use embersync_plugin::package::{self, build_package, validate_plugin_package};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1)
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1).cloned())
}

fn positional(args: &[String], i: usize) -> Option<String> {
    args.iter().filter(|a| !a.starts_with('-')).nth(i).cloned()
}

fn read_manifest(dir: &Path) -> Manifest {
    let bytes = std::fs::read(dir.join(MANIFEST_FILE))
        .unwrap_or_else(|e| die(format!("{}: {e}", dir.join(MANIFEST_FILE).display())));
    Manifest::parse(&bytes).unwrap_or_else(|e| die(e))
}

/// Find the compiled module for the crate in `dir` (honours CARGO_TARGET_DIR and cargo config).
fn find_wasm(dir: &Path) -> PathBuf {
    let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
    let name = toml
        .lines()
        .find_map(|l| {
            l.trim().strip_prefix("name").map(|r| {
                r.trim_start_matches([' ', '='])
                    .trim()
                    .trim_matches('"')
                    .to_string()
            })
        })
        .unwrap_or_else(|| die("Cargo.toml has no package name"))
        .replace('-', "_");
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| die(format!("cargo metadata: {e}")));
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let target = meta["target_directory"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("target"));
    let p = target
        .join("wasm32-unknown-unknown")
        .join("release")
        .join(format!("{name}.wasm"));
    if !p.exists() {
        die(format!("{} not found — run `ember-dev build` first", p.display()));
    }
    p
}

fn collect_files(dir: &Path, m: &Manifest) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    files.insert(
        m.entry.clone(),
        std::fs::read(find_wasm(dir)).unwrap_or_else(|e| die(e)),
    );
    if !m.changelog.is_empty() {
        files.insert(
            m.changelog.clone(),
            std::fs::read(dir.join(&m.changelog)).unwrap_or_else(|e| die(format!("{}: {e}", m.changelog))),
        );
    }
    for extra in ["README.md", "preview.png", "LICENSE"] {
        if let Ok(b) = std::fs::read(dir.join(extra))
            && extra != "LICENSE"
        {
            files.insert(extra.to_string(), b);
        }
    }
    files
}

fn cmd_new(args: &[String]) {
    let dir = PathBuf::from(positional(args, 1).unwrap_or_else(|| die("usage: ember-dev new <dir>")));
    if dir.exists() {
        die(format!("{} already exists", dir.display()));
    }
    let slug = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase().replace([' ', '_'], "-"))
        .unwrap_or_else(|| "my-effect".into());
    let id = arg_value(args, "--id").unwrap_or_else(|| format!("io.github.yourname.{slug}"));
    if !embersync_plugin::manifest::valid_id(&id) {
        die("--id must be lowercase reverse-DNS, e.g. io.github.alice.aurora");
    }
    let name = arg_value(args, "--name").unwrap_or_else(|| slug.clone());
    let sdk = std::env::var("EMBERSYNC_SDK_PATH")
        .map(|p| format!("{{ path = \"{}\" }}", p.replace('\\', "/")))
        .unwrap_or_else(|_| "{ git = \"https://github.com/Domin-Studio/EmberSync\" }".into());
    std::fs::create_dir_all(dir.join("src")).unwrap_or_else(|e| die(e));
    std::fs::create_dir_all(dir.join(".cargo")).unwrap_or_else(|e| die(e));
    let w = |p: &str, s: String| std::fs::write(dir.join(p), s).unwrap_or_else(|e| die(e));
    w(
        ".cargo/config.toml",
        "[build]\ntarget = \"wasm32-unknown-unknown\"\n".into(),
    );
    w(
        "Cargo.toml",
        format!(
            "[package]\nname = \"{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n\n[dependencies]\nembersync-plugin-sdk = {sdk}\n\n[profile.release]\nopt-level = \"s\"\nlto = true\npanic = \"abort\"\nstrip = true\n"
        ),
    );
    w(
        "src/lib.rs",
        include_str!("../../../plugins/template/src/lib.rs").into(),
    );
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../plugins/template/ember-plugin.json")).unwrap_or_default();
    manifest["id"] = id.clone().into();
    manifest["name"] = name.clone().into();
    manifest["effects"][0]["name"] = name.into();
    w(
        MANIFEST_FILE,
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    );
    w(".gitignore", "/target\n*.emberplugin\n".into());
    println!(
        "Created {} ({id}).\nNext: cd {0} && ember-dev build && ember-dev pack",
        dir.display()
    );
}

fn cmd_build(args: &[String]) {
    let dir = PathBuf::from(positional(args, 1).unwrap_or_else(|| ".".into()));
    let st = Command::new("cargo")
        .args(["build", "--release", "--target", "wasm32-unknown-unknown"])
        .current_dir(&dir)
        .status()
        .unwrap_or_else(|e| die(e));
    if !st.success() {
        die("cargo build failed");
    }
    let wasm = find_wasm(&dir);
    package::validate_wasm(&std::fs::read(&wasm).unwrap_or_default()).unwrap_or_else(|e| die(e));
    println!(
        "built {} ({} bytes) — ABI check passed",
        wasm.display(),
        std::fs::metadata(&wasm).map(|m| m.len()).unwrap_or(0)
    );
}

/// Package a theme folder (`ember-theme.json` + any font/background/preview it references).
fn pack_theme(dir: &Path, args: &[String]) {
    let v = embersync_core::APP_VERSION;
    let json = std::fs::read(dir.join(embersync_theme::THEME_FILE)).unwrap_or_else(|e| die(e));
    let theme = embersync_theme::Theme::parse(&json).unwrap_or_else(|e| die(e));
    let bytes = embersync_theme::export(&theme, Some(dir)).unwrap_or_else(|e| die(e));
    let (t, _) = embersync_theme::validate_package(&bytes, v)
        .unwrap_or_else(|e| die(format!("theme does not validate: {e}")));
    let out = arg_value(args, "-o")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join(format!("{}-{}.embertheme", t.id, t.version)));
    std::fs::write(&out, &bytes).unwrap_or_else(|e| die(e));
    println!(
        "{}  ({} bytes)\nsha256 {}",
        out.display(),
        bytes.len(),
        package::sha256_hex(&bytes)
    );
    println!("Upload it as a GitHub Release asset; use this sha256 in the catalogue entry.");
}

fn cmd_pack(args: &[String]) {
    let dir = PathBuf::from(positional(args, 1).unwrap_or_else(|| ".".into()));
    if dir.join(embersync_theme::THEME_FILE).is_file() {
        return pack_theme(&dir, args);
    }
    let m = read_manifest(&dir);
    let files = collect_files(&dir, &m);
    let bytes = build_package(m.clone(), &files).unwrap_or_else(|e| die(e));
    let v = validate_plugin_package(&bytes, embersync_core::APP_VERSION)
        .unwrap_or_else(|e| die(format!("package does not validate: {e}")));
    let out = arg_value(args, "-o")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join(format!("{}-{}.emberplugin", m.id, m.version)));
    std::fs::write(&out, &bytes).unwrap_or_else(|e| die(e));
    println!(
        "{}  ({} bytes)\nsha256 {}",
        out.display(),
        bytes.len(),
        v.package_sha256
    );
    println!("Upload it as a GitHub Release asset; use this sha256 in the catalogue entry.");
}

fn cmd_validate(args: &[String]) {
    let target =
        PathBuf::from(positional(args, 1).unwrap_or_else(|| die("usage: ember-dev validate <path>")));
    let v = embersync_core::APP_VERSION;
    let name = target.to_string_lossy().to_lowercase();
    if name.ends_with(".emberplugin") {
        let r = validate_plugin_package(&std::fs::read(&target).unwrap_or_else(|e| die(e)), v)
            .unwrap_or_else(|e| die(e));
        println!(
            "OK: {} {} — permissions {:?}, sha256 {}",
            r.manifest.id, r.manifest.version, r.manifest.permissions, r.package_sha256
        );
    } else if name.ends_with(".embertheme") {
        let (t, _) = embersync_theme::validate_package(&std::fs::read(&target).unwrap_or_else(|e| die(e)), v)
            .unwrap_or_else(|e| die(e));
        println!("OK: theme {} {}", t.id, t.version);
    } else if name.ends_with(".json") {
        let t = embersync_theme::validate_json(&std::fs::read(&target).unwrap_or_else(|e| die(e)), v)
            .unwrap_or_else(|e| die(e));
        println!("OK: theme {} {}", t.id, t.version);
    } else {
        let m = read_manifest(&target);
        m.validate(v).unwrap_or_else(|e| die(e));
        println!(
            "OK: manifest {} {} (run `ember-dev pack` to validate the full package)",
            m.id, m.version
        );
    }
}

fn cmd_install_dev(args: &[String]) {
    let dir = PathBuf::from(positional(args, 1).unwrap_or_else(|| ".".into()));
    let mut m = read_manifest(&dir);
    let files = collect_files(&dir, &m);
    m.files = files
        .iter()
        .map(|(k, b)| (k.clone(), package::sha256_hex(b)))
        .collect();
    let dst = embersync_core::paths::plugins_dir().join("dev").join(&m.id);
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst).unwrap_or_else(|e| die(e));
    for (p, b) in &files {
        std::fs::write(dst.join(p), b).unwrap_or_else(|e| die(e));
    }
    std::fs::write(
        dst.join(MANIFEST_FILE),
        serde_json::to_vec_pretty(&m).unwrap_or_default(),
    )
    .unwrap_or_else(|e| die(e));
    embersync_plugin::package::validate_plugin_dir(&dst, embersync_core::APP_VERSION)
        .unwrap_or_else(|e| die(e));
    println!(
        "Installed to {}.\nEnable Developer mode in EmberSync (Marketplace → Developer), then enable the plugin under Installed.",
        dst.display()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("new") => cmd_new(&args),
        Some("build") => cmd_build(&args),
        Some("pack") => cmd_pack(&args),
        Some("validate") => cmd_validate(&args),
        Some("install-dev") => cmd_install_dev(&args),
        _ => {
            println!(
                "ember-dev {} — EmberSync plugin & theme tool\n",
                embersync_core::APP_VERSION
            );
            println!("  new <dir> [--id ID] [--name NAME]   create a plugin project");
            println!("  build [dir]                         compile to WebAssembly and check the ABI");
            println!("  pack [dir] [-o file]                create a validated .emberplugin or .embertheme");
            println!("  validate <path>                     check a package, folder or theme");
            println!("  install-dev [dir]                   install into the developer plugins folder");
        }
    }
}
