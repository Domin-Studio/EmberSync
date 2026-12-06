//! Parse a marketplace index exactly as EmberSync does and list what survives sanitising.
//!
//! Usage: cargo run -p embersync-market --example check_index -- <plugins.json|themes.json>...
fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("read index");
        let c = embersync_market::Catalogue::parse(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
        println!("{path}: {:?}, {} entries", c.kind, c.entries.len());
        for e in &c.entries {
            println!(
                "  {} {} [{}] {}",
                e.id,
                e.release.version,
                e.status.label(),
                e.release.download_url(&e.repository)
            );
        }
    }
}
