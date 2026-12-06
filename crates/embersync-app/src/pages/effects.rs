use crate::app::App;
use crate::widgets;
use eframe::egui::{self, RichText};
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
            serde_json::from_slice::<EffectPreset>(&bytes).ok().map(|p| (e.path(), p))
        })
        .collect();
    v.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    v
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(ui, &col, "Effects", "Pick an effect and tune it. Spatial effects flow across all devices on your layout.");
    if app.fx.presets.is_none() {
        app.fx.presets = Some(load_presets());
    }

    // Which spec are we editing?
    let target_spec: EffectSpec = match &app.fx.target {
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

    ui.horizontal(|ui| {
        ui.label("Apply to");
        let label = match &app.fx.target {
            None => "All devices (synchronised)".to_string(),
            Some(id) => st.devices.iter().find(|d| &d.info.id == id).map(|d| d.display_name.clone()).unwrap_or_else(|| id.to_string()),
        };
        egui::ComboBox::from_id_salt("fx-target").selected_text(label).width(280.0).show_ui(ui, |ui| {
            if ui.selectable_label(app.fx.target.is_none(), "All devices (synchronised)").clicked() {
                app.fx.target = None;
            }
            for d in st.devices.iter().filter(|d| d.info.led_count() > 0) {
                if ui.selectable_label(app.fx.target.as_ref() == Some(&d.info.id), &d.display_name).clicked() {
                    app.fx.target = Some(d.info.id.clone());
                }
            }
        });
        if app.fx.target.is_some() && ui.button("Remove device override").clicked() {
            let mut lighting = st.lighting.clone();
            let dev = app.fx.target.clone();
            lighting.overrides.retain(|o| !matches!(&o.target, Target::Device { device } if Some(device) == dev.as_ref()));
            app.send(Request::SetLighting { lighting });
        }
    });
    ui.add_space(8.0);

    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        ui.horizontal(|ui| {
            ui.label(icon::MAGNIFYING_GLASS);
            ui.text_edit_singleline(&mut app.fx.filter);
        });
        egui::ScrollArea::vertical().id_salt("fxlist").show(ui, |ui| {
            let mut cats: Vec<String> = app.effects.iter().map(|e| e.category.clone()).collect();
            cats.sort();
            cats.dedup();
            let filter = app.fx.filter.to_lowercase();
            for cat in cats {
                let items: Vec<_> = app
                    .effects
                    .iter()
                    .filter(|e| e.category == cat && (filter.is_empty() || e.name.to_lowercase().contains(&filter)))
                    .collect();
                if items.is_empty() {
                    continue;
                }
                widgets::section(ui, &col, &cat);
                for e in items {
                    let sel = e.id == target_spec.effect;
                    let plugin = e.id.starts_with("plugin:");
                    let r = ui.selectable_label(sel, RichText::new(format!("{}{}", e.name, if plugin { "  · plugin" } else { "" })).size(15.0));
                    let r = r.on_hover_text(&e.description);
                    if r.clicked() && !sel {
                        new_spec = Some(EffectSpec::new(&e.id));
                    }
                }
            }
        });

        let ui = &mut cols[1];
        widgets::card(ui, &col, |ui| {
            let Some(desc) = app.effects.iter().find(|e| e.id == target_spec.effect).cloned() else {
                ui.label(RichText::new(format!("Effect '{}' is not available.", target_spec.effect)).color(col.warning));
                return;
            };
            ui.label(RichText::new(&desc.name).size(20.0).strong().color(col.text));
            ui.label(RichText::new(&desc.description).color(col.muted));
            if !desc.inputs.is_empty() {
                let names: Vec<String> = desc.inputs.iter().map(|i| format!("{i:?}").to_lowercase()).collect();
                ui.label(RichText::new(format!("Uses: {} (only while this effect is active)", names.join(", "))).size(11.5).color(col.accent));
            }
            ui.separator();
            let mut spec = target_spec.clone();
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
            }
            ui.horizontal(|ui| {
                if ui.button("Reset to defaults").clicked() {
                    spec.params.clear();
                    changed = true;
                }
            });
            if changed {
                new_spec = Some(spec.clone());
            }
            ui.separator();
            widgets::section(ui, &col, "Presets");
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut app.fx.preset_name);
                if ui.button(format!("{}  Save preset", icon::FLOPPY_DISK)).clicked() && !app.fx.preset_name.trim().is_empty() {
                    let name = app.fx.preset_name.trim().to_string();
                    let preset = EffectPreset { name: name.clone(), spec: spec.clone() };
                    let file = embersync_core::paths::presets_dir().join(format!("{}.json", embersync_core::profile::Profile::sanitize_id(&name)));
                    match embersync_core::config::save_json(&file, &preset) {
                        Ok(()) => app.toast(format!("Preset '{name}' saved")),
                        Err(e) => app.toast_err(format!("Could not save preset: {e}")),
                    }
                    app.fx.presets = None;
                }
            });
            let presets = app.fx.presets.clone().unwrap_or_default();
            for (path, p) in presets {
                ui.horizontal(|ui| {
                    if ui.link(&p.name).clicked() {
                        new_spec = Some(p.spec.clone());
                    }
                    if ui.small_button(icon::TRASH).on_hover_text("Delete preset").clicked() {
                        let _ = std::fs::remove_file(&path);
                        app.fx.presets = None;
                    }
                });
            }
        });
    });

    if let Some(spec) = new_spec {
        let mut lighting = st.lighting.clone();
        match &app.fx.target {
            None => lighting.base = spec,
            Some(dev) => {
                lighting.overrides.retain(|o| !matches!(&o.target, Target::Device { device } if device == dev));
                lighting.overrides.push(embersync_core::effect::Assignment { target: Target::Device { device: dev.clone() }, spec });
            }
        }
        app.send(Request::SetLighting { lighting });
    }
}
