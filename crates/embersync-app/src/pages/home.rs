use crate::app::{App, Page};
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::ipc::Request;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    let profile_name = st.profiles.iter().find(|p| p.id == st.active_profile).map(|p| p.name.clone()).unwrap_or_default();
    let effect_name = app
        .effects
        .iter()
        .find(|e| e.id == st.lighting.base.effect)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| st.lighting.base.effect.clone());
    widgets::page_title(ui, &col, "Home", &format!("Profile: {profile_name} · Effect: {effect_name}"));

    egui::ScrollArea::vertical().show(ui, |ui| {
        widgets::card(ui, &col, |ui| {
            super::led_canvas(ui, &col, app.frame.as_ref(), 220.0);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::LIGHTBULB).size(18.0).color(col.accent));
                let mut b = st.lighting.brightness;
                let r = ui.add(egui::Slider::new(&mut b, 0..=100).suffix("%").text("Brightness"));
                if r.changed() {
                    app.send(Request::SetBrightness { brightness: b });
                }
                ui.add_space(16.0);
                if ui.button(format!("{}  Change effect", icon::SPARKLE)).clicked() {
                    app.page = Page::Effects;
                    app.refresh_effects();
                }
                if ui.button(format!("{}  Arrange devices", icon::SQUARES_FOUR)).clicked() {
                    app.page = Page::Layout;
                }
            });
        });
        ui.add_space(12.0);

        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], &col, |ui| {
                widgets::section(ui, &col, "Profiles");
                ui.horizontal_wrapped(|ui| {
                    for p in &st.profiles {
                        let sel = p.id == st.active_profile;
                        if ui.selectable_label(sel, RichText::new(&p.name).size(15.0)).clicked() && !sel {
                            app.send(Request::ActivateProfile { id: p.id.clone() });
                        }
                    }
                });
            });
            widgets::card(&mut cols[1], &col, |ui| {
                widgets::section(ui, &col, "Devices");
                if st.devices.is_empty() {
                    ui.label(RichText::new("No supported devices found.").color(col.muted));
                    ui.horizontal(|ui| {
                        if ui.button("Rescan").clicked() {
                            app.send(Request::Rescan);
                        }
                        if ui.button("Try demo devices").clicked() {
                            app.send(Request::SetDemoDevices { enabled: true });
                        }
                    });
                }
                for d in &st.devices {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(super::devices::kind_icon(d.info.kind)).size(16.0).color(col.accent));
                        if ui.link(&d.display_name).clicked() {
                            app.devices.selected = Some(d.info.id.clone());
                            app.page = Page::Devices;
                        }
                        if let Some(embersync_core::settings::SettingValue::Int(b)) = d.values.get(embersync_core::settings::keys::BATTERY) {
                            ui.label(RichText::new(format!("{}  {b}%", icon::BATTERY_HIGH)).color(col.muted));
                        }
                        if d.last_error.is_some() {
                            ui.label(RichText::new(icon::WARNING).color(col.warning)).on_hover_text(d.last_error.clone().unwrap_or_default());
                        }
                    });
                }
            });
        });
        ui.add_space(12.0);

        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Resource use (EmberSync service)");
            ui.horizontal(|ui| {
                let s = &st.stats;
                widgets::stat(ui, &col, "Private memory", format!("{:.1} MB", s.private_bytes as f64 / 1_048_576.0));
                ui.add_space(24.0);
                widgets::stat(ui, &col, "Working set", format!("{:.1} MB", s.working_set_bytes as f64 / 1_048_576.0));
                ui.add_space(24.0);
                widgets::stat(ui, &col, "Frame rate", if s.animated { format!("{:.0} fps", s.measured_fps) } else { "idle (static)".into() });
                ui.add_space(24.0);
                widgets::stat(ui, &col, "Render time", format!("{} µs", s.frame_time_us));
                ui.add_space(24.0);
                widgets::stat(ui, &col, "Device writes", format!("{:.0}/s", s.device_writes_per_sec));
            });
            if !st.stats.active_inputs.is_empty() {
                ui.label(RichText::new(format!("Active inputs: {}", st.stats.active_inputs.join(", "))).color(col.muted));
            }
        });
        if !st.warnings.is_empty() {
            ui.add_space(12.0);
            widgets::card(ui, &col, |ui| {
                widgets::section(ui, &col, "Notices");
                for w in &st.warnings {
                    ui.label(RichText::new(format!("{}  {w}", icon::WARNING)).color(col.warning));
                }
            });
        }
    });
}
