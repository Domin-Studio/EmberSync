//! Read-only hardware probe: discovers allow-listed devices and reads status/firmware.
//! Sends no lighting frames and changes no settings.
fn main() {
    let mut disc = embersync_hw::discovery::Discovery::new();
    let res = disc.scan(&Default::default(), &|_, _| None);
    for e in &res.errors {
        println!("ERROR {e}");
    }
    for mut d in res.opened {
        let i = d.info().clone();
        println!("\n== {} [{}] {:?} fw={:?}", i.name, i.id, i.support, i.firmware);
        for z in &i.zones {
            println!(
                "   zone {} '{}' leds={} resizable={:?}",
                z.id, z.name, z.led_count, z.resizable
            );
        }
        match d.read_status() {
            Ok(v) => v.iter().for_each(|(k, v)| println!("   status {k} = {v:?}")),
            Err(e) => println!("   status error: {e}"),
        }
    }
}
