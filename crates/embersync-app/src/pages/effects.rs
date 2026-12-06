//! Lighting: a big live canvas of the current effect, its details and the effect gallery on the
//! left; every setting in its own card on the right.

use crate::app::App;
use crate::kit::{self, h};
use crate::widgets;
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::device::DeviceId;
use embersync_core::effect::{EffectPreset, EffectSpec, Target};
use embersync_core::ipc::Request;

#[derive(Default)]
pub struct State {
    /// `None` = the global (synchronised) effect; `Some(device)` = that device's override.
    target: Option<DeviceId>,
    preset_name: String,
    presets: Option<Vec<(std::path::PathBuf, EffectPreset)>>,
    filter: String,
    category: Option<String>,
    favourites_only: bool,
}

fn load_presets() -> Vec<(std::path::PathBuf, EffectPreset)> {
    let dir = embersync_core::paths::presets_dir();
    let mut v: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let bytes = std::fs::read(e.path()).ok()?;
            if bytes.len() > 64 * 1024 {
                return None;
            }
            serde_json::from_slice::<EffectPreset>(&bytes)
                .ok()
                .map(|p| (e.path(), p))
        })
        .collect();
    v.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    v
}

const PANEL_W: f32 = 340.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    if app.fx.presets.is_none() {
        app.fx.presets = Some(load_presets());
    }
    let current: EffectSpec = match &app.fx.target {
        None => st.lighting.base.clone(),
        Some(dev) => st
            .lighting
            .overrides
            .iter()
            .find(|o| matches!(&o.target, Target::Device { device } if device == dev))
            .map(|o| o.spec.clone())
            .unwrap_or_else(|| st.lighting.base.clone()),
    };
    let desc = app.effects.iter().find(|e| e.id == current.effect).cloned();
    let mut new_spec: Option<EffectSpec> = None;
    let left_w = (ui.available_width() - PANEL_W - 18.0).max(420.0);

    ui.horizontal_top(|ui| {
        // ================================================ left: canvas, details, gallery
        ui.allocate_ui_with_layout(vec2(left_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(left_w);
            egui::ScrollArea::vertical().id_salt("fx-left").show(ui, |ui| {
                // ---------------- the big canvas
                let canvas_h = (left_w * 0.42).clamp(220.0, 420.0);
                let (rect, _) = ui.allocate_exact_size(vec2(left_w, canvas_h), Sense::hover());
                let (cols, rows) = (64, 27);
                match app.previews.render("canvas", &current, cols, rows) {
                    Some(colors) => kit::pixel_canvas(ui, "canvas", rect, cols, rows, colors, 14),
                    None => {
                        // Plugin effects run in the service's sandbox: show the real LEDs instead.
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                        crate::pages::led_canvas(&mut child, &col, app.frame.as_ref(), canvas_h);
                    }
                }
                // Overlay: where it runs.
                let lit = st.devices.iter().filter(|d| d.enabled && d.info.led_count() > 0).count();
                let label = match &app.fx.target {
                    None => format!("{}  Live on {lit} devices", icon::BROADCAST),
                    Some(id) => format!(
                        "{}  {}",
                        icon::CROSSHAIR,
                        st.devices.iter().find(|d| &d.info.id == id).map(|d| d.display_name.clone()).unwrap_or_default()
                    ),
                };
                let galley = ui.painter().layout_no_wrap(label, egui::FontId::proportional(12.0), col.text);
                let pill = egui::Rect::from_min_size(rect.right_bottom() - galley.size() - vec2(30.0, 24.0), galley.size() + vec2(18.0, 10.0));
                ui.painter().rect_filled(pill, 10.0, col.bg.gamma_multiply(0.75));
                ui.painter().galley(pill.min + vec2(9.0, 5.0), galley, col.text);
                if st.playback.paused {
                    let p = egui::Rect::from_min_size(rect.left_top() + vec2(14.0, 14.0), vec2(86.0, 24.0));
                    ui.painter().rect_filled(p, 12.0, col.bg.gamma_multiply(0.8));
                    ui.painter().text(p.center(), egui::Align2::CENTER_CENTER, format!("{}  Paused", icon::PAUSE), kit::semibold(12.0), col.text);
                }

                // ---------------- details
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let name = desc.as_ref().map(|d| d.name.clone()).unwrap_or_else(|| current.effect.clone());
                    ui.label(h(name, 26.0, col.text));
                    let fav = st.playback.favorites.contains(&current.effect);
                    if ui
                        .add(egui::Button::new(RichText::new(icon::STAR).size(20.0).color(if fav { col.warning } else { col.muted })).frame(false))
                        .on_hover_text(if fav { "Remove from favourites" } else { "Add to favourites" })
                        .clicked()
                    {
                        let mut pb = st.playback.clone();
                        if fav {
                            pb.favorites.retain(|f| *f != current.effect);
                        } else {
                            pb.favorites.push(current.effect.clone());
                        }
                        app.send(Request::SetPlayback { playback: pb });
                    }
                    if let Some(d) = &desc {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !d.inputs.is_empty() {
                                let names: Vec<String> = d.inputs.iter().map(|i| format!("{i:?}").to_lowercase()).collect();
                                kit::chip(ui, &col, &format!("{}  Uses {}", icon::INFO, names.join(" + ")), false);
                            }
                            let origin = if d.id.starts_with("plugin:") { "Plugin" } else { "Built in" };
                            kit::chip(ui, &col, &format!("{} · {origin}", d.category), false);
                        });
                    }
                });
                match &desc {
                    Some(d) => ui.label(RichText::new(&d.description).color(col.muted)),
                    None => ui.label(RichText::new("This effect isn't available (its plugin is disabled or removed).").color(col.warning)),
                };

                // ---------------- gallery
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    let mut cats: Vec<String> = app.effects.iter().map(|e| e.category.clone()).collect();
                    cats.sort();
                    cats.dedup();
                    if kit::chip(ui, &col, "All", app.fx.category.is_none() && !app.fx.favourites_only).clicked() {
                        app.fx.category = None;
                        app.fx.favourites_only = false;
                    }
                    if kit::chip(ui, &col, &format!("{}  Favourites", icon::STAR), app.fx.favourites_only).clicked() {
                        app.fx.favourites_only = !app.fx.favourites_only;
                    }
                    for c in cats {
                        let sel = app.fx.category.as_deref() == Some(&c);
                        if kit::chip(ui, &col, &c, sel).clicked() {
                            app.fx.category = if sel { None } else { Some(c.clone()) };
                        }
                    }
                    ui.add_space(8.0);
                    ui.add(egui::TextEdit::singleline(&mut app.fx.filter).hint_text(format!("{}  Search effects", icon::MAGNIFYING_GLASS)).desired_width(180.0));
                });
                ui.add_space(12.0);
                let filter = app.fx.filter.to_lowercase();
                let favs = st.playback.favorites.clone();
                let list: Vec<_> = app
                    .effects
                    .iter()
                    .filter(|e| app.fx.category.as_ref().is_none_or(|c| *c == e.category))
                    .filter(|e| !app.fx.favourites_only || favs.contains(&e.id))
                    .filter(|e| filter.is_empty() || e.name.to_lowercase().contains(&filter) || e.description.to_lowercase().contains(&filter))
                    .cloned()
                    .collect();
                let gap = 12.0;
                let per_row = ((left_w + gap) / (160.0 + gap)).floor().max(2.0) as usize;
                let card_w = (left_w - gap * (per_row as f32 - 1.0)) / per_row as f32;
                for row in list.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for e in row {
                            let active = e.id == current.effect;
                            let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 118.0), Sense::click());
                            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                            let p = ui.painter();
                            let thumb = egui::Rect::from_min_size(rect.min, vec2(card_w, 78.0));
                            let spec = if active { current.clone() } else { EffectSpec::new(&e.id) };
                            match app.previews.render(&format!("card-{}", e.id), &spec, 24, 8) {
                                Some(colors) => kit::pixel_canvas(ui, &format!("card-{}", e.id), thumb, 24, 8, colors, 14),
                                None => {
                                    p.rect_filled(thumb, 14, col.surface_alt);
                                    p.text(thumb.center(), egui::Align2::CENTER_CENTER, icon::PUZZLE_PIECE, egui::FontId::proportional(28.0), col.accent2);
                                }
                            }
                            let stroke = if active {
                                egui::Stroke::new(2.0, col.accent)
                            } else {
                                egui::Stroke::new(1.0, col.border.gamma_multiply(0.6 + hover))
                            };
                            p.rect_stroke(thumb, 14, stroke, egui::StrokeKind::Outside);
                            if favs.contains(&e.id) {
                                p.text(thumb.right_top() + vec2(-10.0, 10.0), egui::Align2::RIGHT_TOP, icon::STAR, egui::FontId::proportional(14.0), col.warning);
                            }
                            p.text(
                                rect.left_bottom() + vec2(2.0, -26.0),
                                egui::Align2::LEFT_CENTER,
                                &e.name,
                                if active { kit::semibold(13.5) } else { egui::FontId::proportional(13.5) },
                                if active { col.text } else { col.text.gamma_multiply(0.9) },
                            );
                            p.text(rect.left_bottom() + vec2(2.0, -9.0), egui::Align2::LEFT_CENTER, &e.category, egui::FontId::proportional(11.5), col.muted);
                            if resp.on_hover_text(&e.description).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !active {
                                new_spec = Some(EffectSpec::new(&e.id));
                            }
                        }
                    });
                    ui.add_space(10.0);
                }
                if list.is_empty() {
                    ui.label(RichText::new(if app.fx.favourites_only { "No favourites yet — star an effect to add it." } else { "No effects match." }).color(col.muted));
                }
            });
        });
        ui.add_space(18.0);

        // ================================================ right: settings cards
        ui.allocate_ui_with_layout(vec2(PANEL_W, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(PANEL_W);
            egui::ScrollArea::vertical().id_salt("fx-settings").show(ui, |ui| {
                let inner = PANEL_W - 32.0;
                let card = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                    kit::card_frame(&col, false).inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                        ui.set_width(inner);
                        add(ui);
                    });
                    ui.add_space(10.0);
                };

                // Apply to
                card(ui, &mut |ui| {
                    ui.label(RichText::new("Apply to").color(col.muted));
                    let label = match &app.fx.target {
                        None => "All devices (synchronised)".to_string(),
                        Some(id) => st.devices.iter().find(|d| &d.info.id == id).map(|d| d.display_name.clone()).unwrap_or_else(|| id.to_string()),
                    };
                    egui::ComboBox::from_id_salt("fx-target").selected_text(label).width(inner).show_ui(ui, |ui| {
                        if ui.selectable_label(app.fx.target.is_none(), "All devices (synchronised)").clicked() {
                            app.fx.target = None;
                        }
                        for d in st.devices.iter().filter(|d| d.info.led_count() > 0) {
                            if ui.selectable_label(app.fx.target.as_ref() == Some(&d.info.id), &d.display_name).clicked() {
                                app.fx.target = Some(d.info.id.clone());
                            }
                        }
                    });
                    if app.fx.target.is_some() && kit::ghost(ui, &col, "Use the synchronised effect again").clicked() {
                        let mut lighting = st.lighting.clone();
                        let dev = app.fx.target.clone();
                        lighting.overrides.retain(|o| !matches!(&o.target, Target::Device { device } if Some(device) == dev.as_ref()));
                        app.send(Request::SetLighting { lighting });
                    }
                });

                let Some(d) = desc.clone() else { return };
                let mut spec = current.clone();
                let mut changed = false;
                for p in &d.params {
                    card(ui, &mut |ui| {
                        let mut v = spec.params.get(&p.key).and_then(|v| p.sanitize(v)).unwrap_or_else(|| p.default.clone());
                        if widgets::param_editor(ui, &col, p, &mut v) {
                            spec.params.insert(p.key.clone(), v);
                            changed = true;
                        }
                    });
                }
                if d.params.is_empty() {
                    card(ui, &mut |ui| {
                        ui.label(RichText::new("This effect has no settings.").color(col.muted));
                    });
                } else if kit::ghost(ui, &col, &format!("{}  Reset to defaults", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                    spec.params.clear();
                    changed = true;
                }
                if changed {
                    new_spec = Some(spec.clone());
                }
                ui.add_space(10.0);

                // Presets
                card(ui, &mut |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::BOOKMARKS_SIMPLE).size(16.0).color(col.accent));
                        ui.label(RichText::new("Presets").font(kit::semibold(13.5)).color(col.text));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.fx.preset_name).hint_text("Save these settings as…").desired_width(inner - 70.0));
                        if kit::ghost(ui, &col, "Save").clicked() && !app.fx.preset_name.trim().is_empty() {
                            let name = app.fx.preset_name.trim().to_string();
                            let preset = EffectPreset { name: name.clone(), spec: spec.clone() };
                            let file = embersync_core::paths::presets_dir().join(format!("{}.json", embersync_core::profile::Profile::sanitize_id(&name)));
                            match embersync_core::config::save_json(&file, &preset) {
                                Ok(()) => app.toast(format!("Preset '{name}' saved")),
                                Err(e) => app.toast_err(format!("Could not save preset: {e}")),
                            }
                            app.fx.presets = None;
                            app.fx.preset_name.clear();
                        }
                    });
                    let presets: Vec<_> = app.fx.presets.clone().unwrap_or_default().into_iter().filter(|(_, p)| p.spec.effect == spec.effect).collect();
                    if presets.is_empty() {
                        ui.label(RichText::new("Presets for this effect appear here. Right-click one to delete it.").size(11.5).color(col.muted));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (path, p) in presets {
                            let r = kit::chip(ui, &col, &p.name, p.spec == current);
                            if r.clicked() {
                                new_spec = Some(p.spec.clone());
                            }
                            r.context_menu(|ui| {
                                if ui.button(format!("{}  Delete preset", icon::TRASH)).clicked() {
                                    let _ = std::fs::remove_file(&path);
                                    app.fx.presets = None;
                                    ui.close();
                                }
                            });
                        }
                    });
                });
            });
        });
    });

    if let Some(spec) = new_spec {
        let mut lighting = st.lighting.clone();
        match &app.fx.target {
            None => lighting.base = spec,
            Some(dev) => {
                lighting
                    .overrides
                    .retain(|o| !matches!(&o.target, Target::Device { device } if device == dev));
                lighting.overrides.push(embersync_core::effect::Assignment {
                    target: Target::Device { device: dev.clone() },
                    spec,
                });
            }
        }
        app.send(Request::SetLighting { lighting });
    }
}
