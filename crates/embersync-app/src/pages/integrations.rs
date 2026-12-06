use crate::app::{App, Page};
use crate::kit;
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
    pub ram_pending: Option<std::time::Instant>,
    pawnio: Option<(std::time::Instant, embersync_hw::pawnio::PawnIoStatus)>,
    detected: Option<Vec<String>>,
}

/// Guided setup for RAM lighting: PawnIO driver → verified module → elevated helper.
/// Start the automatic one-time RAM setup (downloads are verified; then one admin prompt).
pub fn begin_ram_setup(app: &mut App) {
    if app.integrations.module_busy {
        return;
    }
    app.integrations.module_busy = true;
    app.toast("Setting up RAM lighting — Windows will ask for permission once.");
    app.tasks().run(crate::tasks::Job::RamSetup);
}

/// Called when the background downloads for the RAM setup finish.
pub fn ram_setup_downloaded(app: &mut App, r: Result<std::path::PathBuf, String>) {
    app.integrations.module_busy = false;
    match r {
        Err(e) => app.toast_err(format!("RAM lighting setup failed: {e}")),
        Ok(installer) => {
            if crate::platform::start_smbus_setup(&installer) {
                app.send(Request::SetRamLighting { enabled: true });
                app.integrations.ram_pending = Some(std::time::Instant::now());
                app.ui_cfg.ram_setup_declined = false;
            } else {
                app.ui_cfg.ram_setup_declined = true;
                app.toast("RAM lighting skipped. You can set it up any time under Integrations.");
            }
            app.ui_cfg.save();
        }
    }
}

/// RAM lighting status panel.
fn ram_card(app: &mut App, ui: &mut egui::Ui, st: &embersync_core::ipc::ServiceState) {
    use crate::kit;
    use embersync_hw::pawnio::PawnIoStatus;
    let col = app.colors.clone();
    if app
        .integrations
        .pawnio
        .is_none_or(|(t, _)| t.elapsed().as_secs() >= 5)
    {
        app.integrations.pawnio = Some((std::time::Instant::now(), embersync_hw::pawnio::status()));
    }
    let driver = app
        .integrations
        .pawnio
        .map(|(_, s)| s)
        .unwrap_or(PawnIoStatus::NotInstalled);
    let detected = app
        .integrations
        .detected
        .get_or_insert_with(embersync_hw::smbios::supported_rgb_ram)
        .clone();
    let helper = crate::platform::smbus_helper_running();
    let sticks = st
        .devices
        .iter()
        .filter(|d| d.info.driver == "crucial-ballistix")
        .count();
    if let Some(t) = app.integrations.ram_pending {
        if sticks > 0 || t.elapsed().as_secs() > 60 {
            app.integrations.ram_pending = None;
        } else if helper && t.elapsed().as_millis() % 3000 < 40 {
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
                    if !detected.is_empty() {
                        widgets::badge(ui, "Verified on hardware", col.accent);
                    }
                });
                let sub = if detected.is_empty() {
                    "No supported RGB memory detected (Crucial Ballistix RGB is supported)".to_string()
                } else {
                    format!("Detected {} × {}", detected.len(), detected[0].split('.').next().unwrap_or(""))
                };
                ui.label(RichText::new(sub).size(12.5).color(col.muted));
            });
        });
        if detected.is_empty() {
            return;
        }
        ui.add_space(10.0);
        let step = |ui: &mut egui::Ui, done: bool, text: &str| {
            ui.horizontal(|ui| {
                let (ic, c) = if done { (icon::CHECK_CIRCLE, col.success) } else { (icon::CIRCLE, col.muted) };
                ui.label(RichText::new(ic).size(17.0).color(c));
                ui.label(RichText::new(text).color(if done { col.text } else { col.muted }));
            });
        };
        step(ui, driver != PawnIoStatus::NotInstalled, "Hardware access driver (signed PawnIO) ready");
        step(ui, helper, "RAM helper running");
        step(ui, sticks > 0, &format!("{sticks} of {} sticks under EmberSync control", detected.len()));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if app.integrations.module_busy || app.integrations.ram_pending.is_some() {
                ui.spinner();
                ui.label(RichText::new("Setting up…").color(col.muted));
            } else if st.ram_lighting && sticks > 0 {
                if kit::ghost(ui, &col, "Turn off RAM lighting").clicked() {
                    app.send(Request::SetRamLighting { enabled: false });
                }
            } else if kit::primary(ui, &col, &format!("{}  Set up RAM lighting", icon::LIGHTNING)).clicked() {
                begin_ram_setup(app);
            }
        });
        ui.label(
            RichText::new(
                "One-time setup: EmberSync installs the signed PawnIO driver and starts its RAM helper automatically from then on. \
                 Windows asks for permission once. The helper only talks to identified RGB controllers and never writes to the memory's SPD chip.",
            )
            .size(11.5)
            .color(col.muted),
        );
    });
    ui.add_space(10.0);
}

/// One reactive input as a tile: what it does, whether it's running, and a one-click effect.
#[allow(clippy::too_many_arguments)]
fn input_tile(
    app: &mut App,
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    st: &embersync_core::ipc::ServiceState,
    glyph: &str,
    title: &str,
    what: &str,
    effect: &str,
    input: &str,
) {
    let running = st.stats.active_inputs.iter().any(|i| i.contains(input));
    kit::card_frame(col, running).inner_margin(16.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(176.0);
        // Columns justify text by default; keep it left-aligned like everywhere else.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                kit::icon_tile(ui, col, glyph, 40.0, col.accent);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).font(kit::semibold(15.0)).color(col.text));
                    if running {
                        kit::status(ui, col, col.success, "Running now");
                    } else {
                        kit::status(ui, col, col.muted, "Idle — uses nothing");
                    }
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new(what).size(12.5).color(col.muted));
            ui.add_space(8.0);
            let active = st.lighting.base.effect == effect;
            if active {
                kit::chip(ui, col, &format!("{}  In use", icon::CHECK), true);
            } else if kit::primary(ui, col, &format!("{}  Use this effect", icon::SPARKLE)).clicked() {
                let mut l = st.lighting.clone();
                l.base = EffectSpec::new(effect);
                app.send(Request::SetLighting { lighting: l });
                app.page = Page::Effects;
                app.refresh_effects();
            }
        });
    });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    ui.label(
        RichText::new("Hardware access, reactive inputs and network lighting. Inputs only run while an effect uses them.")
            .color(col.muted),
    );
    ui.add_space(10.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        ram_card(app, ui, &st);
        ui.add_space(4.0);
        kit::overline(ui, &col, "Reactive inputs");
        ui.add_space(4.0);
        let temp_help = if st.hw_sensors.as_ref().is_some_and(|s| !s.temps.is_empty()) {
            "Colour follows CPU load, memory use or the CPU temperature, read from your motherboard's monitoring chip (read-only)."
        } else {
            "Colour follows CPU load, memory use or temperature. Real CPU temperatures come from the motherboard chip once the hardware helper is set up."
        };
        ui.columns(3, |c| {
            input_tile(app, &mut c[0], &col, &st, icon::WAVEFORM, "Audio visualiser",
                "Reacts to what you hear (system output). Nothing is recorded and the microphone is never used.",
                "builtin:audio_spectrum", "audio");
            input_tile(app, &mut c[1], &col, &st, icon::MONITOR, "Screen ambience",
                "Devices take the colours of the matching area of your screen, from a tiny ~64 px capture.",
                "builtin:screen_ambience", "screen");
            input_tile(app, &mut c[2], &col, &st, icon::THERMOMETER, "Temperature & load", temp_help, "builtin:sensor", "sensors");
        });
        ui.add_space(12.0);

        kit::card_frame(&col, false).inner_margin(18.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                kit::icon_tile(ui, &col, icon::WIFI_HIGH, 40.0, col.accent);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Network LED controllers").font(kit::semibold(15.0)).color(col.text));
                        widgets::badge(ui, "Experimental", col.warning);
                    });
                    ui.label(
                        RichText::new("WLED and other DDP receivers on your local network (UDP 4048). Not yet tested with a physical controller.")
                            .size(12.5)
                            .color(col.muted),
                    );
                });
            });
            ui.add_space(10.0);
            let mut devices = st.network_devices.clone();
            let mut changed = false;
            let mut remove = None;
            for (i, d) in devices.iter().enumerate() {
                egui::Frame::new().fill(col.surface_alt).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::LIGHTBULB_FILAMENT).color(col.accent));
                        ui.label(RichText::new(&d.name).font(kit::semibold(13.0)).color(col.text));
                        ui.label(RichText::new(format!("{} · {} LEDs", d.address, d.led_count)).size(12.0).color(col.muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new(icon::TRASH).color(col.muted)).frame(false)).on_hover_text("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(i) = remove {
                devices.remove(i);
                changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.integrations.name).hint_text("Name (e.g. Desk strip)").desired_width(170.0));
                ui.add(egui::TextEdit::singleline(&mut app.integrations.address).hint_text("IP or host, e.g. 192.168.1.50").desired_width(200.0));
                if app.integrations.leds == 0 {
                    app.integrations.leds = 60;
                }
                ui.add(egui::DragValue::new(&mut app.integrations.leds).range(1..=4096).suffix(" LEDs"));
                if kit::ghost(ui, &col, &format!("{}  Add controller", icon::PLUS)).clicked() {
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
                        app.integrations.name.clear();
                    } else {
                        app.toast_err("Enter a host name or IP address");
                    }
                }
            });
            if changed {
                app.send(Request::SetNetworkDevices { devices });
            }
        });
        ui.add_space(12.0);

        kit::card_frame(&col, false).inner_margin(18.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            kit::overline(ui, &col, "Coming later");
            for (glyph, title, what) in [
                (icon::GAME_CONTROLLER, "Game integrations", "Starting with games that publish an official state API, such as CS2 Game State Integration."),
                (icon::PLUGS_CONNECTED, "OpenRGB bridge", "Drive devices that a running OpenRGB server already controls."),
                (icon::FAN, "Fan control", "Fan curves from CPU and board temperatures, with hard safety limits."),
            ] {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).size(16.0).color(col.muted));
                    ui.label(RichText::new(title).font(kit::semibold(13.0)).color(col.text));
                    ui.label(RichText::new(what).size(12.0).color(col.muted));
                });
            }
        });
    });
}
