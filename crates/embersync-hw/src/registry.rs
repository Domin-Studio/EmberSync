//! The allow-list of USB devices EmberSync will talk to.
//!
//! A device is only opened if its VID, PID **and** interface / usage page match an entry here.
//! `support` must only be `Verified` for hardware physically tested by maintainers; see
//! `docs/hardware/compatibility.md`.

use embersync_core::device::{DeviceKind, SupportLevel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// ASUS Aura USB mainboard controller (onboard LEDs + ARGB headers).
    AuraUsbMainboard,
    /// Razer Chroma "extended matrix" devices.
    RazerExtended {
        transaction_id: u8,
        led_id: u8,
        rows: u8,
        cols: u8,
    },
    /// SteelSeries Aerox 5 Wireless (wired cable or 2.4 GHz dongle).
    SteelSeriesAerox5 { wireless: bool },
    /// SteelSeries Arctis Pro Wireless base station.
    ArctisProWireless,
    /// HyperX QuadCast S microphone RGB.
    HyperXQuadcastS,
}

#[derive(Debug, Clone, Copy)]
pub struct KnownUsb {
    pub vid: u16,
    pub pid: u16,
    pub vendor: &'static str,
    pub name: &'static str,
    pub kind: DeviceKind,
    pub protocol: Protocol,
    /// Required USB interface number, if the protocol lives on a specific interface.
    pub interface: Option<i32>,
    /// Required HID usage page, if known.
    pub usage_page: Option<u16>,
    pub support: SupportLevel,
}

const fn usb(
    vid: u16,
    pid: u16,
    vendor: &'static str,
    name: &'static str,
    kind: DeviceKind,
    protocol: Protocol,
    interface: Option<i32>,
    usage_page: Option<u16>,
    support: SupportLevel,
) -> KnownUsb {
    KnownUsb {
        vid,
        pid,
        vendor,
        name,
        kind,
        protocol,
        interface,
        usage_page,
        support,
    }
}

use DeviceKind as K;
use Protocol as P;
use SupportLevel::{Experimental as Exp, Verified as Ver};

pub const ASUS: u16 = 0x0B05;
pub const RAZER: u16 = 0x1532;
pub const STEELSERIES: u16 = 0x1038;

// Verified = physically tested by the maintainers on 2026-12-06 (see docs/hardware/compatibility.md
// for the per-feature breakdown). Everything else is implemented from protocol research only.
pub static KNOWN_USB: &[KnownUsb] = &[
    // ASUS Aura USB mainboard controllers (protocol: OpenRGB AsusAuraUSBController research).
    usb(
        ASUS,
        0x1939,
        "ASUS",
        "Aura LED Controller (mainboard)",
        K::Motherboard,
        P::AuraUsbMainboard,
        None,
        Some(0xFF72),
        Ver,
    ),
    usb(
        ASUS,
        0x18F3,
        "ASUS",
        "Aura LED Controller (mainboard)",
        K::Motherboard,
        P::AuraUsbMainboard,
        None,
        Some(0xFF72),
        Exp,
    ),
    usb(
        ASUS,
        0x19AF,
        "ASUS",
        "Aura LED Controller (mainboard)",
        K::Motherboard,
        P::AuraUsbMainboard,
        None,
        Some(0xFF72),
        Exp,
    ),
    usb(
        ASUS,
        0x1AA6,
        "ASUS",
        "Aura LED Controller (mainboard)",
        K::Motherboard,
        P::AuraUsbMainboard,
        None,
        Some(0xFF72),
        Exp,
    ),
    usb(
        ASUS,
        0x1BED,
        "ASUS",
        "Aura LED Controller (mainboard)",
        K::Motherboard,
        P::AuraUsbMainboard,
        None,
        Some(0xFF72),
        Exp,
    ),
    // Razer (protocol: openrazer / OpenRGB research).
    usb(
        RAZER,
        0x023F,
        "Razer",
        "Cynosa Lite",
        K::Keyboard,
        P::RazerExtended {
            transaction_id: 0x3F,
            led_id: 0x05,
            rows: 1,
            cols: 1,
        },
        Some(2),
        Some(0x0001),
        Ver,
    ),
    // SteelSeries Aerox 5 Wireless (protocol: rivalcfg research). Wired = cable, wireless = dongle.
    usb(
        STEELSERIES,
        0x1854,
        "SteelSeries",
        "Aerox 5 Wireless",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: false },
        Some(3),
        None,
        Ver,
    ),
    usb(
        STEELSERIES,
        0x185E,
        "SteelSeries",
        "Aerox 5 Wireless Destiny 2 Edition",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: false },
        Some(3),
        None,
        Exp,
    ),
    usb(
        STEELSERIES,
        0x1862,
        "SteelSeries",
        "Aerox 5 Wireless Diablo IV Edition",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: false },
        Some(3),
        None,
        Exp,
    ),
    usb(
        STEELSERIES,
        0x1852,
        "SteelSeries",
        "Aerox 5 Wireless (2.4 GHz)",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: true },
        Some(3),
        None,
        Exp,
    ),
    usb(
        STEELSERIES,
        0x185C,
        "SteelSeries",
        "Aerox 5 Wireless Destiny 2 (2.4 GHz)",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: true },
        Some(3),
        None,
        Exp,
    ),
    usb(
        STEELSERIES,
        0x1860,
        "SteelSeries",
        "Aerox 5 Wireless Diablo IV (2.4 GHz)",
        K::Mouse,
        P::SteelSeriesAerox5 { wireless: true },
        Some(3),
        None,
        Exp,
    ),
    // SteelSeries Arctis Pro Wireless (protocol: HeadsetControl research).
    usb(
        STEELSERIES,
        0x1290,
        "SteelSeries",
        "Arctis Pro Wireless",
        K::Headset,
        P::ArctisProWireless,
        Some(0),
        Some(0xFF00),
        Ver,
    ),
    // HyperX QuadCast S (protocol: OpenRGB research). Interface 0, vendor usage page 0xFF90.
    usb(
        0x0951,
        0x171F,
        "HyperX",
        "QuadCast S",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        Some(0xFF90),
        Ver,
    ),
    usb(
        0x03F0,
        0x0F8B,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
    usb(
        0x03F0,
        0x068C,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
    usb(
        0x03F0,
        0x0294,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
    usb(
        0x03F0,
        0x028C,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
    usb(
        0x03F0,
        0x048C,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
    usb(
        0x03F0,
        0x0D8B,
        "HyperX",
        "QuadCast S (HP)",
        K::Microphone,
        P::HyperXQuadcastS,
        Some(0),
        None,
        Exp,
    ),
];

pub fn lookup(vid: u16, pid: u16) -> Option<&'static KnownUsb> {
    KNOWN_USB.iter().find(|k| k.vid == vid && k.pid == pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_entries() {
        for (i, a) in KNOWN_USB.iter().enumerate() {
            for b in &KNOWN_USB[i + 1..] {
                assert!(
                    !(a.vid == b.vid && a.pid == b.pid),
                    "{:04x}:{:04x} duplicated",
                    a.vid,
                    a.pid
                );
            }
        }
    }

    #[test]
    fn unknown_devices_are_not_matched() {
        assert!(lookup(0x046D, 0xC52B).is_none()); // Logitech receiver: not supported yet
        assert!(lookup(ASUS, 0x1939).is_some());
    }
}
