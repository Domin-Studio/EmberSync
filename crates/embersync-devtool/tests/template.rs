//! `ember-dev new` writes `template/lib.rs` and `template/ember-plugin.json` into new projects.
//! Compile the template here (its own unit test runs too) and check the manifest validates,
//! so a broken starter can never ship.

#[path = "../template/lib.rs"]
mod template;

#[test]
fn template_manifest_validates() {
    let mut m: embersync_plugin::manifest::Manifest =
        serde_json::from_str(include_str!("../template/ember-plugin.json"))
            .expect("template manifest parses");
    // `ember-dev pack` adds the file hashes; simulate that.
    m.files.insert(m.entry.clone(), "0".repeat(64));
    m.validate(embersync_core::APP_VERSION)
        .expect("template manifest is valid");
}
