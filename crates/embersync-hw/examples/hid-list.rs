//! Read-only: list HID collections. Sends nothing to any device.
fn main() {
    let api = hidapi::HidApi::new().expect("hidapi");
    let mut v: Vec<_> = api.device_list().collect();
    v.sort_by_key(|d| {
        (
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
        )
    });
    for d in v {
        println!(
            "{:04x}:{:04x} if={:>2} up={:04x} u={:04x} {:?} {:?} {}",
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
            d.usage(),
            d.manufacturer_string().unwrap_or(""),
            d.product_string().unwrap_or(""),
            d.path().to_string_lossy()
        );
    }
}
