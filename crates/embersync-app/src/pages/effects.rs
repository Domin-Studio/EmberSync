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
    let mut new_spec: Option<EffectSpec> = None;

    let inspector_w = 360.0;
    let gallery_w = ui.available_width() - inspector_w - 20.0;
    ui.horizontal_top(|ui| {
        // ------------------------------------------------ gallery
        ui.allocate_ui_with_layout(vec2(gallery_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(gallery_w);
            ui.horizontal_wrapped(|ui| {
                let mut cats: Vec<String> = app.effects.iter().map(|e| e.category.clone()).collect();
                cats.sort();
                cats.dedup();
                if kit::chip(ui, &col, "All", app.fx.category.is_none()).clicked() {
                    app.fx.category = None;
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
            let list: Vec<_> = app
                .effects
                .iter()
                .filter(|e| app.fx.category.as_ref().is_none_or(|c| *c == e.category))
                .filter(|e| filter.is_empty() || e.name.to_lowercase().contains(&filter) || e.description.to_lowercase().contains(&filter))
                .cloned()
                .collect();
            let card_w = 196.0;
            let per_row = ((gallery_w + 12.0) / (card_w + 12.0)).floor().max(1.0) as usize;
            let card_w = (gallery_w - 12.0 * (per_row as f32 - 1.0)) / per_row as f32;
            egui::ScrollArea::vertical().id_salt("fx-gallery").show(ui, |ui| {
                for row in list.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for e in row {
                            let active = e.id == current.effect;
                            let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 150.0), Sense::click());
                            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                            let p = ui.painter();
                            let border = if active { col.accent } else { col.border };
                            p.rect_filled(rect, 14, if active { col.surface_alt } else { col.surface });
                            p.rect_stroke(rect, 14, egui::Stroke::new(if active { 2.0 } else { 1.0 + hover * 0.5 }, border), egui::StrokeKind::Inside);
                            let panel = egui::Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(rect.width() - 20.0, 84.0));
                            let spec = if active { current.clone() } else { EffectSpec::new(&e.id) };
                            match app.previews.render(&format!("card-{}", e.id), &spec, 20, 6) {
                                Some(colors) => kit::led_panel(p, panel, 20, 6, colors, col.bg),
                                None => {
                                    p.rect_filled(panel, 10, col.bg);
                                    p.text(panel.center(), egui::Align2::CENTER_CENTER, icon::PUZZLE_PIECE, egui::FontId::proportional(30.0), col.accent2);
                                }
                            }
                            p.text(rect.left_bottom() + vec2(12.0, -38.0), egui::Align2::LEFT_CENTER, &e.name, kit::semibold(14.5), col.text);
                            let sub = if e.id.starts_with("plugin:") { format!("{} · plugin", e.category) } else { e.category.clone() };
                            p.text(rect.left_bottom() + vec2(12.0, -18.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(12.0), col.muted);
                            if active {
                                let badge = egui::Rect::from_min_size(egui::pos2(rect.right() - 64.0, rect.bottom() - 30.0), vec2(54.0, 20.0));
                                p.rect_filled(badge, 10, col.accent.gamma_multiply(0.2));
                                p.text(badge.center(), egui::Align2::CENTER_CENTER, "Active", kit::semibold(11.5), col.accent);
                            }
                            if resp.on_hover_text(&e.description).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !active {
                                new_spec = Some(EffectSpec::new(&e.id));
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
                if list.is_empty() {
                    ui.label(RichText::new("No effects match.").color(col.muted));
                }
            });
        });
        ui.add_space(20.0);

        // ------------------------------------------------ inspector
        ui.allocate_ui_with_layout(vec2(inspector_w, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().id_salt("fx-inspector").show(ui, |ui| {
                kit::card_frame(&col, false).inner_margin(18.0).show(ui, |ui| {
                    ui.set_width(inspector_w - 36.0);
                    let desc = app.effects.iter().find(|e| e.id == current.effect).cloned();
                    let panel_w = inspector_w - 36.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(panel_w, 120.0), Sense::hover());
                    match app.previews.render("inspector", &current, 28, 8) {
                        Some(colors) => kit::led_panel(ui.painter(), rect, 28, 8, colors, col.bg),
                        None => {
                            ui.painter().rect_filled(rect, 10, col.bg);
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Preview runs on your devices", egui::FontId::proportional(13.0), col.muted);
                        }
                    }
                    ui.add_space(12.0);
                    let Some(desc) = desc else {
                        ui.label(RichText::new(format!("Effect '{}' is not available (plugin disabled or removed).", current.effect)).color(col.warning));
                        return;
                    };
                    ui.label(h(&desc.name, 21.0, col.text));
                    ui.label(RichText::new(&desc.description).color(col.muted));
                    if !desc.inputs.is_empty() {
                        let names: Vec<String> = desc.inputs.iter().map(|i| format!("{i:?}").to_lowercase()).collect();
                        ui.add_space(4.0);
                        kit::chip(ui, &col, &format!("{}  Uses {} while active", icon::INFO, names.join(" + ")), false);
                    }
                    ui.add_space(12.0);
                    kit::overline(ui, &col, "Apply to");
                    let label = match &app.fx.target {
                        None => "All devices (synchronised)".to_string(),
                        Some(id) => st.devices.iter().find(|d| &d.info.id == id).map(|d| d.display_name.clone()).unwrap_or_else(|| id.to_string()),
                    };
                    egui::ComboBox::from_id_salt("fx-target").selected_text(label).width(panel_w).show_ui(ui, |ui| {
                        if ui.selectable_label(app.fx.target.is_none(), "All devices (synchronised)").clicked() {
                            app.fx.target = None;
                        }
                        for d in st.devices.iter().filter(|d| d.info.led_count() > 0) {
                            if ui.selectable_label(app.fx.target.as_ref() == Some(&d.info.id), &d.display_name).clicked() {
                                app.fx.target = Some(d.info.id.clone());
                            }
                        }
                    });
                    if app.fx.target.is_some() && kit::ghost(ui, &col, "Remove device override").clicked() {
                        let mut lighting = st.lighting.clone();
                        let dev = app.fx.target.clone();
                        lighting.overrides.retain(|o| !matches!(&o.target, Target::Device { device } if Some(device) == dev.as_ref()));
                        app.send(Request::SetLighting { lighting });
                    }
                    ui.add_space(12.0);
                    kit::overline(ui, &col, "Settings");
                    let mut spec = current.clone();
                    let mut changed = false;
                    for p in &desc.params {
                        let mut v = spec.params.get(&p.key).and_then(|v| p.sanitize(v)).unwrap_or_else(|| p.default.clone());
                        if widgets::param_editor(ui, &col, p, &mut v) {
                            spec.params.insert(p.key.clone(), v);
                            changed = true;
                        }
                    }
                    if desc.params.is_empty() {
                        ui.label(RichText::new("This effect has no settings.").color(col.muted));
                    } else if kit::ghost(ui, &col, &format!("{}  Reset to defaults", icon::ARROW_COUNTER_CLOCKWISE)).clicked() {
                        spec.params.clear();
                        changed = true;
                    }
                    if changed {
                        new_spec = Some(spec.clone());
                    }
                    ui.add_space(14.0);
                    kit::overline(ui, &col, "Presets");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut app.fx.preset_name).hint_text("Preset name").desired_width(panel_w - 92.0));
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
                    let presets = app.fx.presets.clone().unwrap_or_default();
                    if presets.is_empty() {
                        ui.label(RichText::new("Saved presets appear here.").size(12.0).color(col.muted));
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
