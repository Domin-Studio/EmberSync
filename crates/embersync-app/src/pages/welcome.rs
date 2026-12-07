//! First-run welcome: what EmberSync found, pick a starting look, three tips. Shown once.

use crate::app::{App, Page};
use crate::kit;
use crate::pages::devices::kind_icon;
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::effect::EffectSpec;
use embersync_core::ipc::Request;

const LOOKS: [(&str, &str); 6] = [
    ("builtin:rainbow_wave", "Rainbow wave"),
    ("builtin:wave", "Colour wave"),
    ("builtin:breathing", "Breathing"),
    ("builtin:fire", "Fire"),
    ("builtin:static", "Static colour"),
    ("builtin:twinkle", "Twinkle"),
];

pub fn show(app: &mut App, ctx: &egui::Context) {
    if app.ui_cfg.welcomed {
        return;
    }
    let Some(st) = app.state.clone() else { return };
    let col = app.colors.clone();
    let mut finish = false;
    let frame = egui::Frame::new()
        .fill(col.surface)
        .stroke(egui::Stroke::new(1.0, col.border))
        .corner_radius(16.0)
        .inner_margin(26.0);
    egui::Modal::new(egui::Id::NULL.with("welcome")).frame(frame).show(ctx, |ui| {
        ui.set_width(560.0);
        let step = app.welcome_step;
        // Step dots.
        ui.horizontal(|ui| {
            for i in 0..3 {
                let (r, _) = ui.allocate_exact_size(vec2(if i == step { 22.0 } else { 8.0 }, 8.0), Sense::hover());
                ui.painter().rect_filled(r, 4.0, if i == step { col.accent } else { col.border });
            }
        });
        ui.add_space(12.0);
        match step {
            0 => {
                ui.horizontal(|ui| {
                    crate::widgets::logo(ui, 44.0);
                    ui.vertical(|ui| {
                        ui.label(kit::h("Welcome to EmberSync", 24.0, col.text));
                        ui.label(RichText::new("One light, fast app for all your RGB, fans and peripherals.").color(col.muted));
                    });
                });
                ui.add_space(14.0);
                let lit: Vec<_> = st.devices.iter().collect();
                ui.label(RichText::new(format!("We found {} device{}:", lit.len(), if lit.len() == 1 { "" } else { "s" })).font(kit::semibold(14.0)).color(col.text));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for d in &lit {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(kind_icon(d.info.kind)).size(18.0).color(col.accent));
                            ui.label(RichText::new(&d.display_name).color(col.text));
                            ui.label(RichText::new(d.info.kind.label()).size(12.0).color(col.muted));
                        });
                    }
                    if lit.is_empty() {
                        ui.label(RichText::new("Nothing yet. Plug in a supported device, or turn on demo devices in Settings to look around.").color(col.muted));
                    }
                });
            }
            1 => {
                ui.label(kit::h("Pick a starting look", 22.0, col.text));
                ui.label(RichText::new("It applies to every device right away. You can change it any time.").color(col.muted));
                ui.add_space(12.0);
                for row in LOOKS.chunks(3) {
                    ui.horizontal(|ui| {
                        for (id, name) in row {
                            let active = st.lighting.base.effect == *id;
                            let (rect, resp) = ui.allocate_exact_size(vec2(172.0, 96.0), Sense::click());
                            let thumb = egui::Rect::from_min_size(rect.min, vec2(172.0, 70.0));
                            if let Some(colors) = app.previews.render(&format!("welcome-{id}"), &EffectSpec::new(id), 18, 6) {
                                kit::pixel_canvas(ui, &format!("welcome-{id}"), thumb, 18, 6, colors, 12);
                            }
                            let stroke = if active { egui::Stroke::new(2.0, col.accent) } else { egui::Stroke::new(1.0, col.border) };
                            ui.painter().rect_stroke(thumb, 12, stroke, egui::StrokeKind::Outside);
                            ui.painter().text(rect.left_bottom() + vec2(2.0, -10.0), egui::Align2::LEFT_CENTER, *name, if active { kit::semibold(13.0) } else { egui::FontId::proportional(13.0) }, col.text);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                let mut lighting = st.lighting.clone();
                                lighting.base = EffectSpec::new(id);
                                app.send(Request::SetLighting { lighting });
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
            }
            _ => {
                ui.label(kit::h("You're set", 22.0, col.text));
                ui.add_space(8.0);
                for (glyph, title, text) in [
                    (icon::PLAY_CIRCLE, "Now-playing bar", "Pause, skip or shuffle effects from the bar at the bottom. Star favourites to cycle through them."),
                    (icon::SQUARES_FOUR, "Layout", "Arrange devices like your desk so waves flow across them. Auto-arrange does it in one click."),
                    (icon::FAN, "Cooling & Monitoring", "Temperatures, fan speeds and fan curves — the BIOS stays in charge unless you change a fan."),
                ] {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(glyph).size(22.0).color(col.accent));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).font(kit::semibold(14.0)).color(col.text));
                            ui.label(RichText::new(text).size(12.5).color(col.muted));
                        });
                    });
                    ui.add_space(8.0);
                }
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if step < 2 && ui.add(egui::Button::new(RichText::new("Skip").color(col.muted)).frame(false)).clicked() {
                finish = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if step < 2 {
                    if kit::primary(ui, &col, &format!("Next  {}", icon::ARROW_RIGHT)).clicked() {
                        app.welcome_step += 1;
                    }
                } else if kit::primary(ui, &col, &format!("{}  Start", icon::CHECK)).clicked() {
                    finish = true;
                    app.go(Page::Home);
                }
                if step > 0 && kit::ghost(ui, &col, "Back").clicked() {
                    app.welcome_step -= 1;
                }
            });
        });
    });
    if finish {
        app.ui_cfg.welcomed = true;
        app.ui_cfg.save();
    }
}
