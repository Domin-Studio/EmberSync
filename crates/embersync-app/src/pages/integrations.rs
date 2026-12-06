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
    pub module_busy: bool,
    /// Set after launching the helper: rescan until the RAM appears (or 20 s pass).
    ram_pending: Option<std::time::Instant>,
    pawnio: Option<(std::time::Instant, embersync_hw::pawnio::PawnIoStatus)>,
}

/// Guided setup for RAM lighting: PawnIO driver → verified module → elevated helper.
fn ram_card(app: &mut App, ui: &mut egui::Ui, st: &embersync_core::ipc::ServiceState) {
    use crate::kit;
    use embersync_hw::pawnio::PawnIoStatus;
    let col = app.colors.clone();
    // Re-check the driver at most every 5 s (cheap: one CreateFile call).
    let refresh = app
        .integrations
        .pawnio
        .is_none_or(|(t, _)| t.elapsed().as_secs() >= 5);
    if refresh {
        app.integrations.pawnio = Some((std::time::Instant::now(), embersync_hw::pawnio::status()));
    }
    let driver = app
        .integrations
        .pawnio
        .map(|(_, s)| s)
        .unwrap_or(PawnIoStatus::NotInstalled);
    let module = embersync_core::paths::data_dir()
        .join("pawnio")
        .join(embersync_hw::pawnio::SMBUS_MODULE)
        .exists();
    let helper = crate::platform::smbus_helper_running();
    let sticks = st
        .devices
        .iter()
        .filter(|d| d.info.driver == "crucial-ballistix")
        .count();
    if let Some(t) = app.integrations.ram_pending {
        if sticks > 0 || t.elapsed().as_secs() > 20 {
            app.integrations.ram_pending = None;
        } else if helper && t.elapsed().as_millis() % 2000 < 40 {
            app.send(Request::Rescan);
        }
    }
    kit::card_frame(&col, false).inner_margin(20.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            kit::icon_tile(ui, &col, icon::CPU, 44.0, col.accent);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(kit::h("Memory (RAM) lighting", 17.0, col.text));
                    widgets::badge(ui, "Experimental", col.warning);
                });
                ui.label(RichText::new("Crucial Ballistix RGB · uses the signed PawnIO driver for SMBus access").size(12.5).color(col.muted));
            });
        });
        ui.add_space(10.0);
        let step = |ui: &mut egui::Ui, done: bool, text: &str| {
            ui.horizontal(|ui| {
                let (ic, c) = if done { (icon::CHECK_CIRCLE, col.success) } else { (icon::CIRCLE, col.muted) };
                ui.label(RichText::new(ic).size(17.0).color(c));
                ui.label(RichText::new(text).color(if done { col.text } else { col.muted }));
            });
        };
        step(ui, driver != PawnIoStatus::NotInstalled, "PawnIO driver installed");
        if driver == PawnIoStatus::NotInstalled && kit::ghost(ui, &col, &format!("{}  Get PawnIO (pawnio.eu)", icon::ARROW_SQUARE_OUT)).clicked() {
            crate::platform::open_url("https://pawnio.eu/");
        }
        step(ui, module, "SMBus module downloaded from PawnIO's GitHub releases and checksum-verified");
        if !module {
            let label = if app.integrations.module_busy { "Downloading…" } else { "Download module" };
            if kit::ghost(ui, &col, &format!("{}  {label}", icon::DOWNLOAD_SIMPLE)).clicked() && !app.integrations.module_busy {
                app.integrations.module_busy = true;
                app.tasks().run(crate::tasks::Job::PawnIoModule);
            }
        }
        step(ui, helper, "RAM helper running (needs administrator approval once per session)");
        step(ui, sticks > 0, &format!("RAM found: {sticks} stick(s)"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ready = driver != PawnIoStatus::NotInstalled && module;
            if st.ram_lighting && helper {
                if kit::ghost(ui, &col, "Turn off RAM lighting").clicked() {
                    app.send(Request::SetRamLighting { enabled: false });
                }
            } else if !ready {
                ui.add_enabled(false, egui::Button::new(format!("{}  Enable RAM lighting", icon::LIGHTNING)));
            } else if kit::primary(ui, &col, &format!("{}  Enable RAM lighting", icon::LIGHTNING)).clicked() {
                if crate::platform::start_smbus_helper() {
                    app.send(Request::SetRamLighting { enabled: true });
                    app.integrations.ram_pending = Some(std::time::Instant::now());
                } else {
                    app.toast_err("The RAM helper wasn't started (administrator approval declined?)");
                }
            }
            if app.integrations.ram_pending.is_some() {
                ui.spinner();
                ui.label(RichText::new("Looking for your RAM…").color(col.muted));
            }
        });
        ui.label(
            RichText::new("Safety: the helper identifies controllers with reads only, never writes to the memory's SPD chip, and shares the SMBus lock other hardware tools use.")
                .size(11.5)
                .color(col.muted),
        );
    });
    ui.add_space(10.0);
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
        ram_card(app, ui, &st);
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
