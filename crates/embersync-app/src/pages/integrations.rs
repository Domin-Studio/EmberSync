use crate::app::{App, Page};
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::config::NetworkDevice;
use embersync_core::effect::EffectSpec;
use embersync_core::ipc::Request;

#[derive(Default)]
pub struct State {
    name: String,
    address: String,
    leds: u16,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(
        ui,
        &col,
        "Integrations",
        "Reactive inputs and network lighting. Inputs run only while an effect uses them.",
    );
    let active = st.stats.active_inputs.join(", ");
    egui::ScrollArea::vertical().show(ui, |ui| {
        let use_effect = |app: &mut App, ui: &mut egui::Ui, title: &str, ic: &str, what: &str, effect: &str, input: &str| {
            widgets::card(ui, &col, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ic).size(22.0).color(col.accent));
                    ui.label(RichText::new(title).size(17.0).strong().color(col.text));
                    if active.contains(input) {
                        widgets::badge(ui, "Running", col.success);
                    } else {
                        widgets::badge(ui, "Off", col.muted);
                    }
                });
                ui.label(RichText::new(what).color(col.muted));
                if ui.button("Use this effect").clicked() {
                    let mut l = st.lighting.clone();
                    l.base = EffectSpec::new(effect);
                    app.send(Request::SetLighting { lighting: l });
                    app.page = Page::Effects;
                    app.refresh_effects();
                }
            });
            ui.add_space(8.0);
        };
        use_effect(app, ui, "Audio visualiser", icon::WAVEFORM,
            "Reacts to what you hear (system output, WASAPI loopback). Nothing is recorded; the microphone is never used.",
            "builtin:audio_spectrum", "audio");
        use_effect(app, ui, "Screen ambience", icon::MONITOR,
            "Devices take the colours of the matching area of your main screen. The capture is downscaled on the GPU (~64 px wide) to keep CPU use low.",
            "builtin:screen_ambience", "screen");
        use_effect(app, ui, "Temperature & load", icon::THERMOMETER,
            "Colour follows CPU load, memory use or the ACPI thermal-zone temperature. Per-core CPU temperatures need a kernel driver, which EmberSync does not install; many desktops report no thermal zone.",
            "builtin:sensor", "sensors");

        widgets::card(ui, &col, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::WIFI_HIGH).size(22.0).color(col.accent));
                ui.label(RichText::new("Network LED controllers (WLED / DDP)").size(17.0).strong().color(col.text));
                widgets::badge(ui, "Experimental", col.warning);
            });
            ui.label(RichText::new("Sends colours over your local network (UDP 4048). Not yet tested with a physical WLED controller.").color(col.muted));
            let mut devices = st.network_devices.clone();
            let mut changed = false;
            let mut remove = None;
            for (i, d) in devices.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{} — {} ({} LEDs)", d.name, d.address, d.led_count));
                    if ui.small_button(icon::TRASH).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                devices.remove(i);
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.integrations.name).hint_text("Name").desired_width(120.0));
                ui.add(egui::TextEdit::singleline(&mut app.integrations.address).hint_text("192.168.1.50").desired_width(140.0));
                if app.integrations.leds == 0 {
                    app.integrations.leds = 60;
                }
                ui.add(egui::DragValue::new(&mut app.integrations.leds).range(1..=4096).suffix(" LEDs"));
                if ui.button("Add").clicked() {
                    let addr = app.integrations.address.trim().to_string();
                    let valid = !addr.is_empty() && addr.len() < 128 && addr.chars().all(|c| c.is_ascii_alphanumeric() || ".:-[]".contains(c));
                    if valid {
                        devices.push(NetworkDevice {
                            name: if app.integrations.name.trim().is_empty() { "WLED".into() } else { app.integrations.name.trim().into() },
                            address: addr,
                            led_count: app.integrations.leds,
                        });
                        changed = true;
                        app.integrations.address.clear();
                    } else {
                        app.toast_err("Enter a host name or IP address");
                    }
                }
            });
            if changed {
                app.send(Request::SetNetworkDevices { devices });
            }
        });
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Planned (not available yet)");
            ui.label(RichText::new("• Game integrations — starting with games that publish an official state API (e.g. CS2 Game State Integration).").color(col.muted));
            ui.label(RichText::new("• OpenRGB bridge — drive devices that a running OpenRGB server already controls.").color(col.muted));
            ui.label(RichText::new("These are listed so you know they're coming; there are no switches for them until they work.").size(11.5).color(col.muted));
        });
    });
}
