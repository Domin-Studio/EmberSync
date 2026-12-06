//! Read-only: list memory modules from SMBIOS and which are supported RGB RAM.
fn main() {
    for (m, p) in embersync_hw::smbios::memory_modules() {
        println!("{m:<24} {p}");
    }
    println!(
        "supported RGB RAM: {:?}",
        embersync_hw::smbios::supported_rgb_ram()
    );
}
