//! Render `assets/embersync-icon.svg` to the PNG sizes embedded in the apps.
//!
//! Usage: cargo run -p embersync-core --example render_icon
fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let svg = std::fs::read(root.join("assets/embersync-icon.svg")).expect("read svg");
    let tree = resvg::usvg::Tree::from_data(&svg, &resvg::usvg::Options::default()).expect("parse svg");
    for size in [16u32, 24, 32, 48, 64, 128, 256, 512] {
        let mut pm = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        let s = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(s, s),
            &mut pm.as_mut(),
        );
        let out = root.join(format!("assets/icon/embersync-{size}.png"));
        pm.save_png(&out).expect("write png");
        println!("{}", out.display());
    }
}
