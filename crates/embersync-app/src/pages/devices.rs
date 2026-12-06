use crate::app::App;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::device::{DeviceId, DeviceKind};
use embersync_core::effect::{Assignment, EffectSpec, Target};
use embersync_core::ipc::Request;
use embersync_core::settings::{SettingGroup, SettingValue};
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    pub selected: Option<DeviceId>,
    tab: Option<Tab>,
    rename: Option<String>,
    scratch: HashMap<String, Option<SettingValue>>,
    zone_sizes: HashMap<String, u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Performance,
    Lighting,
    Buttons,
    Audio,
    Power,
    Info,
}

pub fn kind_icon(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Keyboard => icon::KEYBOARD,
        DeviceKind::Mouse => icon::MOUSE,
        DeviceKind::Headset => icon::HEADPHONES,
        DeviceKind::Microphone => icon::MICROPHONE,
        DeviceKind::Motherboard => icon::CIRCUITRY,
        DeviceKind::Gpu | DeviceKind::Memory => icon::CPU,
        DeviceKind::LedStrip | DeviceKind::Controller => icon::LIGHTBULB,
        DeviceKind::Cooler => icon::WAVEFORM,
        _ => icon::CUBE,
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(
        ui,
        &col,
        "Devices",
        "Everything EmberSync can see, with the settings each device really supports.",
    );
    if app
        .devices
        .selected
        .as_ref()
        .is_none_or(|s| !st.devices.iter().any(|d| &d.info.id == s))
    {
        app.devices.selected = st.devices.first().map(|d| d.info.id.clone());
    }
    ui.horizontal_top(|ui| {
        // Device list
        ui.vertical(|ui| {
            ui.set_width(260.0);
            for d in &st.devices {
                let sel = app.devices.selected.as_ref() == Some(&d.info.id);
                let resp = egui::Frame::new()
                    .fill(if sel { col.surface_alt } else { col.surface })
                    .stroke(egui::Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { col.accent } else { col.border }))
                    .corner_radius(col.radius.saturating_add(2))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind_icon(d.info.kind)).size(22.0).color(if sel { col.accent } else { col.muted }));
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&d.display_name).strong().color(col.text));
                                let mut sub = format!("{} · {}", d.info.vendor, d.info.kind.label());
                                if let Some(SettingValue::Int(b)) = d.values.get(embersync_core::settings::keys::BATTERY) {
                                    sub.push_str(&format!(" · {b}%"));
                                }
                                ui.label(RichText::new(sub).size(11.5).color(col.muted));
                            });
                        });
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() && !sel {
                    app.devices.selected = Some(d.info.id.clone());
                    app.devices.tab = None;
                    app.devices.rename = None;
                }
                ui.add_space(6.0);
            }
            ui.add_space(8.0);
            if ui.button(format!("{}  Rescan devices", icon::ARROWS_CLOCKWISE)).clicked() {
                app.send(Request::Rescan);
                app.toast("Rescanned USB devices");
            }
            ui.label(RichText::new("Close other RGB software (Armoury Crate, Synapse, SignalRGB…) — two apps can't drive one controller.").size(11.0).color(col.muted));
        });
        ui.add_space(16.0);
        ui.vertical(|ui| {
            let Some(id) = app.devices.selected.clone() else {
                ui.label(RichText::new("No devices. Connect a supported device or enable demo devices in Settings.").color(col.muted));
                return;
            };
            let Some(d) = st.devices.iter().find(|d| d.info.id == id).cloned() else { return };
            // Tabs: only those with content.
            let has = |g: SettingGroup| d.info.settings.iter().any(|s| s.group == g);
            let mut tabs = vec![(Tab::Overview, "Overview")];
            if has(SettingGroup::Performance) {
                tabs.push((Tab::Performance, "Performance"));
            }
            if !d.info.zones.is_empty() || has(SettingGroup::Lighting) {
                tabs.push((Tab::Lighting, "Lighting"));
            }
            if has(SettingGroup::Buttons) {
                tabs.push((Tab::Buttons, "Buttons / Keys"));
            }
            if has(SettingGroup::Audio) {
                tabs.push((Tab::Audio, "Audio"));
            }
            if has(SettingGroup::Power) {
                tabs.push((Tab::Power, "Power"));
            }
            tabs.push((Tab::Info, "Device information"));
            let tab = app.devices.tab.filter(|t| tabs.iter().any(|(x, _)| x == t)).unwrap_or(Tab::Overview);
            crate::kit::card_frame(&col, false).inner_margin(20.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    crate::kit::icon_tile(ui, &col, kind_icon(d.info.kind), 60.0, col.accent);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(crate::kit::h(&d.display_name, 22.0, col.text));
                        let conn = match &d.info.connection {
                            embersync_core::device::Connection::Usb { .. } => "USB",
                            embersync_core::device::Connection::Network { .. } => "Network",
                            embersync_core::device::Connection::Mock => "Simulated",
                            embersync_core::device::Connection::Plugin { .. } => "Plugin",
                        };
                        let fw = d.info.firmware.as_deref().map(|f| format!(" · firmware {f}")).unwrap_or_default();
                        ui.label(RichText::new(format!("{} · {} · {conn}{fw}", d.info.vendor, d.info.kind.label())).color(col.muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            widgets::support_badge(ui, &col, d.info.support);
                            if let Some(SettingValue::Int(b)) = d.values.get(embersync_core::settings::keys::BATTERY) {
                                ui.add_space(8.0);
                                let charging = matches!(d.values.get(embersync_core::settings::keys::CHARGING), Some(SettingValue::Bool(true)));
                                crate::kit::battery(ui, &col, *b, charging);
                            }
                        });
                    });
                });
            });
            ui.add_space(12.0);
            let labels: Vec<&str> = tabs.iter().map(|(_, l)| *l).collect();
            let idx = tabs.iter().position(|(t, _)| *t == tab).unwrap_or(0);
            if let Some(i) = crate::kit::segmented(ui, &col, &labels, idx) {
                app.devices.tab = Some(tabs[i].0);
            }
            ui.add_space(12.0);
            egui::ScrollArea::vertical().id_salt("devpage").show(ui, |ui| match tab {
                Tab::Overview => overview(app, ui, &d),
                Tab::Lighting => lighting(app, ui, &d),
                Tab::Info => info(app, ui, &d),
                Tab::Performance => settings_group(app, ui, &d, SettingGroup::Performance),
                Tab::Buttons => settings_group(app, ui, &d, SettingGroup::Buttons),
                Tab::Audio => settings_group(app, ui, &d, SettingGroup::Audio),
                Tab::Power => settings_group(app, ui, &d, SettingGroup::Power),
            });
        });
    });
}

fn overview(app: &mut App, ui: &mut egui::Ui, d: &embersync_core::ipc::DeviceEntry) {
    let col = app.colors.clone();
    widgets::card(ui, &col, |ui| {
        ui.horizontal(|ui| {
            if d.info.led_count() > 0 {
                let mut enabled = d.enabled;
                let changed = crate::kit::toggle(ui, &col, &mut enabled).changed();
                ui.label(RichText::new("Control lighting").color(col.text));
                ui.add_space(12.0);
                if changed {
                    app.send(Request::SetDeviceEnabled {
                        device: d.info.id.clone(),
                        enabled,
                    });
                }
                if ui
                    .button(format!("{}  Identify", icon::EYE))
                    .on_hover_text("Flash this device white for a moment")
                    .clicked()
                {
                    app.send(Request::Identify {
                        device: d.info.id.clone(),
                    });
                }
            }
            if ui
                .button(format!("{}  Refresh status", icon::ARROW_CLOCKWISE))
                .clicked()
            {
                app.send(Request::RefreshDeviceStatus {
                    device: d.info.id.clone(),
                });
            }
        });
        ui.horizontal(|ui| {
            ui.label("Name");
            let name = app.devices.rename.get_or_insert_with(|| d.display_name.clone());
            let r = ui.text_edit_singleline(name);
            if r.lost_focus() {
                let n = name.clone();
                app.send(Request::RenameDevice {
                    device: d.info.id.clone(),
                    name: n,
                });
            }
        });
        // Status values (battery etc.) inline.
        for s in d
            .info
            .settings
            .iter()
            .filter(|s| matches!(s.kind, embersync_core::settings::SettingKind::Status))
        {
            let mut scratch = None;
            widgets::setting_editor(ui, &col, s, d.values.get(&s.key), &mut scratch);
        }
        if let Some(e) = &d.last_error {
            ui.label(RichText::new(format!("{}  Last error: {e}", icon::WARNING)).color(col.warning));
        }
    });
    if !d.info.notes.is_empty() {
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Good to know");
            for n in &d.info.notes {
                ui.label(RichText::new(format!("•  {n}")).color(col.muted));
            }
        });
    }
}

fn settings_group(app: &mut App, ui: &mut egui::Ui, d: &embersync_core::ipc::DeviceEntry, g: SettingGroup) {
    let col = app.colors.clone();
    let mut to_apply = Vec::new();
    widgets::card(ui, &col, |ui| {
        for s in d.info.settings.iter().filter(|s| s.group == g) {
            let key = format!("{}/{}", d.info.id, s.key);
            let scratch = app.devices.scratch.entry(key).or_default();
            if let Some(v) = widgets::setting_editor(ui, &col, s, d.values.get(&s.key), scratch) {
                to_apply.push((s.key.clone(), v));
            }
            if !s.help.is_empty() {
                ui.label(RichText::new(&s.help).size(11.5).color(col.muted));
            }
            ui.add_space(6.0);
        }
    });
    ui.label(
        RichText::new("Changes apply immediately and are saved in the active profile, so different profiles can use different settings.")
            .size(11.5)
            .color(col.muted),
    );
    for (key, value) in to_apply {
        if app.send(Request::SetDeviceSetting {
            device: d.info.id.clone(),
            key: key.clone(),
            value,
        }) {
            app.toast(format!("{} updated", key.replace('_', " ")));
        }
    }
}

fn lighting(app: &mut App, ui: &mut egui::Ui, d: &embersync_core::ipc::DeviceEntry) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::card(ui, &col, |ui| {
        widgets::section(ui, &col, "Zones");
        for z in &d.info.zones {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&z.name).color(col.text));
                ui.label(RichText::new(format!("{} LEDs", z.led_count)).color(col.muted));
                if let Some((min, max)) = z.resizable {
                    let key = format!("{}/{}", d.info.id, z.id);
                    let v = app.devices.zone_sizes.entry(key.clone()).or_insert(z.led_count);
                    let r = ui.add(egui::DragValue::new(v).range(min..=max).suffix(" LEDs"));
                    if (r.lost_focus() || r.drag_stopped()) && *v != z.led_count {
                        let leds = *v;
                        app.send(Request::ResizeZone {
                            device: d.info.id.clone(),
                            zone: z.id.clone(),
                            leds,
                        });
                    }
                    ui.label(
                        RichText::new("set to the number of LEDs connected")
                            .size(11.0)
                            .color(col.muted),
                    );
                }
            });
        }
    });
    ui.add_space(8.0);
    // Hardware lighting settings (e.g. brightness).
    if d.info.settings.iter().any(|s| s.group == SettingGroup::Lighting) {
        settings_group(app, ui, d, SettingGroup::Lighting);
        ui.add_space(8.0);
    }
    widgets::card(ui, &col, |ui| {
        widgets::section(ui, &col, "Effect for this device");
        let current = st
            .lighting
            .overrides
            .iter()
            .find(|o| matches!(&o.target, Target::Device { device } if *device == d.info.id));
        let label = current
            .and_then(|o| app.effects.iter().find(|e| e.id == o.spec.effect))
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "Follow the global effect (synchronised)".into());
        let mut choice: Option<Option<String>> = None;
        egui::ComboBox::from_id_salt("dev-effect")
            .selected_text(label)
            .width(320.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_none(), "Follow the global effect (synchronised)")
                    .clicked()
                {
                    choice = Some(None);
                }
                for e in &app.effects {
                    if ui
                        .selectable_label(current.is_some_and(|o| o.spec.effect == e.id), &e.name)
                        .clicked()
                    {
                        choice = Some(Some(e.id.clone()));
                    }
                }
            });
        if let Some(ch) = choice {
            let mut lighting = st.lighting.clone();
            lighting
                .overrides
                .retain(|o| !matches!(&o.target, Target::Device { device } if *device == d.info.id));
            if let Some(effect) = ch {
                lighting.overrides.push(Assignment {
                    target: Target::Device {
                        device: d.info.id.clone(),
                    },
                    spec: EffectSpec::new(&effect),
                });
            }
            app.send(Request::SetLighting { lighting });
        }
        ui.label(
            RichText::new("Fine-tune per-device effect parameters on the Effects page.")
                .size(11.5)
                .color(col.muted),
        );
    });
}

fn info(app: &mut App, ui: &mut egui::Ui, d: &embersync_core::ipc::DeviceEntry) {
    let col = app.colors.clone();
    widgets::card(ui, &col, |ui| {
        egui::Grid::new("devinfo")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).color(col.muted));
                    ui.label(RichText::new(v).color(col.text));
                    ui.end_row();
                };
                row(ui, "Vendor", d.info.vendor.clone());
                row(ui, "Model", d.info.name.clone());
                row(ui, "Type", d.info.kind.label().into());
                row(ui, "Driver", d.info.driver.clone());
                row(ui, "Support", d.info.support.label().into());
                row(
                    ui,
                    "Firmware",
                    d.info
                        .firmware
                        .clone()
                        .unwrap_or_else(|| "Not reported by the device".into()),
                );
                row(
                    ui,
                    "Connection",
                    match &d.info.connection {
                        embersync_core::device::Connection::Usb { vid, pid, interface } => {
                            format!("USB {vid:04X}:{pid:04X}, interface {interface}")
                        }
                        embersync_core::device::Connection::Network { address } => {
                            format!("Network {address}")
                        }
                        embersync_core::device::Connection::Mock => "Simulated".into(),
                        embersync_core::device::Connection::Plugin { plugin_id } => {
                            format!("Plugin {plugin_id}")
                        }
                    },
                );
                row(ui, "LEDs", d.info.led_count().to_string());
                row(ui, "Device ID", d.info.id.to_string());
            });
        ui.label(RichText::new("Firmware updates are not offered: vendor firmware can't be redistributed, and a bad flash can brick hardware.").size(11.5).color(col.muted));
    });
}
