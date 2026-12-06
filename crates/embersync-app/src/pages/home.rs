use crate::app::{App, Page};
use crate::kit::{self, h};
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::effect::{EffectSpec, ParamValue};
use embersync_core::ipc::Request;
use embersync_core::settings::{SettingValue, keys};

const QUICK: [(&str, &str); 6] = [
    ("builtin:rainbow_wave", "Rainbow wave"),
    ("builtin:wave", "Ember wave"),
    ("builtin:breathing", "Breathing"),
    ("builtin:fire", "Fire"),
    ("builtin:comet", "Comet"),
    ("builtin:twinkle", "Twinkle"),
];

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    let effect_name = app
        .effects
        .iter()
        .find(|e| e.id == st.lighting.base.effect)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| st.lighting.base.effect.clone());
    let profile = st
        .profiles
        .iter()
        .find(|p| p.id == st.active_profile)
        .map(|p| p.name.clone())
        .unwrap_or_default();

    egui::ScrollArea::vertical().show(ui, |ui| {
        let full = ui.available_width();
        let right_w = 330.0_f32.min(full * 0.34);
        let left_w = full - right_w - 16.0;
        ui.horizontal_top(|ui| {
            // ------------------------------------------------ now playing
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                kit::card_frame(&col, false).inner_margin(22.0).show(ui, |ui| {
                    ui.set_width(left_w - 44.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            kit::overline(ui, &col, "Now playing");
                            ui.label(h(&effect_name, 26.0, col.text));
                            ui.label(RichText::new(format!("Profile · {profile}   ·   {} devices synchronised", st.devices.iter().filter(|d| d.enabled && d.info.led_count() > 0).count())).color(col.muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                            if st.stats.animated {
                                kit::chip(ui, &col, &format!("{}  {:.0} fps", icon::LIGHTNING, st.stats.measured_fps), true);
                            } else {
                                kit::chip(ui, &col, &format!("{}  Static · 0% CPU", icon::LEAF), true);
                            }
                        });
                    });
                    ui.add_space(14.0);
                    super::led_canvas(ui, &col, app.frame.as_ref(), 230.0);
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if kit::primary(ui, &col, &format!("{}  Browse effects", icon::SPARKLE)).clicked() {
                            app.go(Page::Effects);
                        }
                        if kit::ghost(ui, &col, &format!("{}  Arrange layout", icon::SQUARES_FOUR)).clicked() {
                            app.go(Page::Layout);
                        }
                        if kit::ghost(ui, &col, &format!("{}  Profiles", icon::USER_SWITCH)).clicked() {
                            app.go(Page::Profiles);
                        }
                    });
                });
            });
            ui.add_space(16.0);
            // ------------------------------------------------ quick effects
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                kit::card_frame(&col, false).inner_margin(18.0).show(ui, |ui| {
                    ui.set_width(right_w - 36.0);
                    kit::overline(ui, &col, "Quick effects");
                    ui.add_space(6.0);
                    let tile_w = (right_w - 36.0 - 10.0) / 2.0;
                    for row in QUICK.chunks(2) {
                        ui.horizontal(|ui| {
                            for (id, name) in row {
                                let spec = EffectSpec::new(id).with("speed", ParamValue::Float(0.6));
                                let active = st.lighting.base.effect == *id;
                                let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, 92.0), Sense::click());
                                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
                                let p = ui.painter();
                                let panel = egui::Rect::from_min_size(rect.min, vec2(rect.width(), 62.0));
                                if let Some(colors) = app.previews.render(&format!("quick-{id}"), &spec, 14, 4) {
                                    kit::led_panel(p, panel, 14, 4, colors, col.surface_alt);
                                }
                                let stroke_c = if active { col.accent } else { col.border.gamma_multiply(1.0 + hover) };
                                p.rect_stroke(panel, 10, egui::Stroke::new(if active { 2.0 } else { 1.0 }, stroke_c), egui::StrokeKind::Outside);
                                p.text(
                                    egui::pos2(rect.left() + 2.0, rect.bottom() - 14.0),
                                    egui::Align2::LEFT_CENTER,
                                    *name,
                                    if active { kit::semibold(13.0) } else { egui::FontId::proportional(13.0) },
                                    if active { col.text } else { col.muted },
                                );
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    let mut l = st.lighting.clone();
                                    l.base = EffectSpec::new(id);
                                    app.send(Request::SetLighting { lighting: l });
                                }
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            });
        });
        ui.add_space(16.0);

        // ------------------------------------------------ devices
        ui.horizontal(|ui| {
            ui.label(h("Your devices", 18.0, col.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if kit::ghost(ui, &col, &format!("{}  Manage", icon::DEVICES)).clicked() {
                    app.go(Page::Devices);
                }
            });
        });
        ui.add_space(6.0);
        if st.devices.is_empty() {
            kit::card_frame(&col, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    kit::icon_tile(ui, &col, icon::MAGNIFYING_GLASS, 52.0, col.accent);
                    ui.label(h("No supported devices found", 17.0, col.text));
                    ui.label(RichText::new("Close other RGB software, then rescan — or try EmberSync with demo devices.").color(col.muted));
                    ui.horizontal(|ui| {
                        if kit::primary(ui, &col, "Rescan").clicked() {
                            app.send(Request::Rescan);
                        }
                        if kit::ghost(ui, &col, "Use demo devices").clicked() {
                            app.send(Request::SetDemoDevices { enabled: true });
                        }
                    });
                });
            });
        }
        let tile_w = 250.0;
        let per_row = ((ui.available_width() + 12.0) / (tile_w + 12.0)).floor().max(1.0) as usize;
        let tile_w = (ui.available_width() - 12.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for row in st.devices.chunks(per_row) {
            ui.horizontal_top(|ui| {
                for d in row {
                    let resp = ui
                        .allocate_ui_with_layout(vec2(tile_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            kit::card_frame(&col, false)
                                .show(ui, |ui| {
                                    ui.set_width(tile_w - 34.0);
                                    ui.horizontal(|ui| {
                                        kit::icon_tile(ui, &col, super::devices::kind_icon(d.info.kind), 44.0, col.accent);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&d.display_name).font(kit::semibold(14.5)).color(col.text));
                                            ui.label(RichText::new(format!("{} · {}", d.info.vendor, d.info.kind.label())).size(12.0).color(col.muted));
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let (c, t) = match (&d.last_error, d.info.led_count()) {
                                            (Some(_), _) => (col.warning, "Attention needed"),
                                            (None, 0) => (col.success, "Connected"),
                                            (None, _) if !d.enabled => (col.muted, "Lighting off"),
                                            _ => (col.success, "Synchronised"),
                                        };
                                        kit::status(ui, &col, c, t);
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if let Some(SettingValue::Int(b)) = d.values.get(keys::BATTERY) {
                                                let charging = matches!(d.values.get(keys::CHARGING), Some(SettingValue::Bool(true)));
                                                kit::battery(ui, &col, *b, charging);
                                            }
                                        });
                                    });
                                })
                                .response
                        })
                        .inner
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        app.devices.selected = Some(d.info.id.clone());
                        app.go(Page::Devices);
                    }
                }
            });
            ui.add_space(12.0);
        }

        // ------------------------------------------------ cooling (read-only)
        if let Some(hw) = st.hw_sensors.as_ref().filter(|s| !s.temps.is_empty() || !s.fans.is_empty()) {
            ui.add_space(4.0);
            kit::card_frame(&col, false).inner_margin(20.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    kit::overline(ui, &col, "Temperatures & fans");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if kit::ghost(ui, &col, &format!("{}  Fans & cooling", icon::FAN)).clicked() {
                            app.go(Page::Cooling);
                        }
                        ui.label(RichText::new(hw.chip.clone()).size(12.0).color(col.muted));
                    });
                });
                ui.add_space(6.0);
                let spinning: Vec<_> = hw.fans.iter().filter(|f| f.rpm.is_some_and(|r| r > 0)).collect();
                let idle = hw.fans.len() - spinning.len();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true), |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    for t in &hw.temps {
                        reading(ui, &col, icon::THERMOMETER, format!("{:.0} °C", t.celsius), &t.name);
                    }
                    for f in &spinning {
                        reading(ui, &col, icon::FAN, format!("{} rpm", f.rpm.unwrap_or(0)), &f.name);
                    }
                });
                if idle > 0 {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("{idle} more fan headers report 0 rpm (nothing connected, or the fan is stopped)."))
                            .size(12.0)
                            .color(col.muted),
                    );
                }
            });
            ui.add_space(12.0);
        }

        // ------------------------------------------------ performance
        ui.add_space(4.0);
        kit::card_frame(&col, false).inner_margin(20.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    kit::overline(ui, &col, "EmberSync footprint");
                    ui.label(h(format!("{:.1} MB", st.stats.private_bytes as f64 / 1_048_576.0), 30.0, col.text));
                    ui.label(RichText::new("service memory — no telemetry, no account, nothing in the background you didn't ask for").size(12.0).color(col.muted));
                });
                ui.add_space(24.0);
                let hist: Vec<f32> = app.mem_history.iter().copied().collect();
                kit::sparkline(ui, &col, &hist, vec2(260.0, 64.0), col.accent);
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    stat(ui, &col, "Render time", format!("{} µs", st.stats.frame_time_us));
                    stat(ui, &col, "Device writes", format!("{:.0} / s", st.stats.device_writes_per_sec));
                    stat(ui, &col, "Uptime", fmt_uptime(st.stats.uptime_secs));
                });
            });
        });
        if !st.warnings.is_empty() {
            ui.add_space(12.0);
            kit::card_frame(&col, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                kit::overline(ui, &col, "Notices");
                for w in &st.warnings {
                    ui.label(RichText::new(format!("{}  {w}", icon::WARNING)).color(col.warning));
                }
            });
        }
    });
}

fn stat(ui: &mut egui::Ui, col: &crate::style::Colors, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(col.muted));
        ui.label(RichText::new(value).font(kit::semibold(13.0)).color(col.text));
    });
}

fn fmt_uptime(s: u64) -> String {
    if s >= 86_400 {
        format!("{}d {}h", s / 86_400, s % 86_400 / 3600)
    } else if s >= 3600 {
        format!("{}h {}m", s / 3600, s % 3600 / 60)
    } else {
        format!("{}m", s / 60)
    }
}

/// One sensor tile: icon, value, label.
fn reading(ui: &mut egui::Ui, col: &crate::style::Colors, glyph: &str, value: String, label: &str) {
    egui::Frame::new()
        .fill(col.surface_alt)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(130.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(glyph).size(22.0).color(col.accent));
                ui.vertical(|ui| {
                    ui.label(RichText::new(value).font(kit::semibold(17.0)).color(col.text));
                    ui.label(RichText::new(label).size(11.5).color(col.muted));
                });
            });
        });
}
