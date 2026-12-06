use crate::app::App;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::ipc::Request;
use embersync_core::profile::Profile;

#[derive(Default)]
pub struct State {
    new_name: String,
    selected: Option<String>,
    new_exe: String,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(
        ui,
        &col,
        "Profiles",
        "A profile stores lighting and device settings (DPI, polling rate, sidetone…) together.",
    );
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        for p in &st.profiles {
            let active = p.id == st.active_profile;
            widgets::card(ui, &col, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            app.profiles.selected.as_deref() == Some(&p.id),
                            RichText::new(&p.name).size(16.0).strong(),
                        )
                        .clicked()
                    {
                        app.profiles.selected = Some(p.id.clone());
                    }
                    if active {
                        widgets::badge(ui, "Active", col.success);
                    } else if ui.button("Activate").clicked() {
                        app.send(Request::ActivateProfile { id: p.id.clone() });
                    }
                    let n: usize = p.device_settings.values().map(|m| m.len()).sum();
                    if n > 0 {
                        ui.label(
                            RichText::new(format!("{n} device settings"))
                                .size(11.5)
                                .color(col.muted),
                        );
                    }
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut app.profiles.new_name);
            if ui.button(format!("{}  New from current", icon::PLUS)).clicked()
                && !app.profiles.new_name.trim().is_empty()
            {
                let name = app.profiles.new_name.trim().to_string();
                let base = st.profiles.iter().find(|p| p.id == st.active_profile).cloned();
                let mut p = Profile::new(&Profile::sanitize_id(&name), &name, st.lighting.clone());
                if let Some(b) = base {
                    p.device_settings = b.device_settings;
                }
                if st.profiles.iter().any(|x| x.id == p.id) {
                    p.id = format!("{}-{}", p.id, st.profiles.len() + 1);
                }
                app.profiles.selected = Some(p.id.clone());
                app.send(Request::SaveProfile { profile: p });
                app.profiles.new_name.clear();
            }
        });
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  Import profile…", icon::DOWNLOAD_SIMPLE))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("EmberSync profile", &["json"])
                    .pick_file()
            {
                match std::fs::read(&path)
                    .ok()
                    .filter(|b| b.len() < 512 * 1024)
                    .and_then(|b| serde_json::from_slice::<Profile>(&b).ok())
                {
                    Some(p) => {
                        app.send(Request::SaveProfile { profile: p });
                        app.toast("Profile imported");
                    }
                    None => app.toast_err("That file is not a valid EmberSync profile."),
                }
            }
        });

        let ui = &mut cols[1];
        let Some(sel) = app.profiles.selected.clone().or(Some(st.active_profile.clone())) else {
            return;
        };
        let Some(mut p) = st.profiles.iter().find(|p| p.id == sel).cloned() else {
            return;
        };
        widgets::card(ui, &col, |ui| {
            let mut save = false;
            ui.horizontal(|ui| {
                ui.label("Name");
                save |= ui.text_edit_singleline(&mut p.name).lost_focus();
            });
            ui.label(RichText::new(format!("Effect: {}", p.lighting.base.effect)).color(col.muted));
            let mut b = p.lighting.brightness;
            if ui
                .add(egui::Slider::new(&mut b, 0..=100).text("Brightness").suffix("%"))
                .drag_stopped()
            {
                p.lighting.brightness = b;
                save = true;
            }
            widgets::section(ui, &col, "Switch automatically when these apps are in front");
            let mut remove = None;
            for (i, exe) in p.auto_activate_for.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(exe);
                    if ui.small_button(icon::X).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                p.auto_activate_for.remove(i);
                save = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.profiles.new_exe).hint_text("e.g. cs2.exe"));
                if ui.button("Add").clicked() {
                    let exe: String = app
                        .profiles
                        .new_exe
                        .trim()
                        .chars()
                        .filter(|c| !c.is_control() && !"\\/:".contains(*c))
                        .take(64)
                        .collect();
                    if exe.to_ascii_lowercase().ends_with(".exe") {
                        p.auto_activate_for.push(exe);
                        save = true;
                        app.profiles.new_exe.clear();
                    } else {
                        app.toast_err("Enter an executable file name ending in .exe");
                    }
                }
            });
            ui.label(
                RichText::new(
                    "When none of the listed apps is in front, EmberSync returns to the profile you chose.",
                )
                .size(11.5)
                .color(col.muted),
            );
            widgets::section(ui, &col, "Device settings stored in this profile");
            if p.device_settings.is_empty() {
                ui.label(
                    RichText::new(
                        "None yet — change settings on the Devices page while this profile is active.",
                    )
                    .color(col.muted),
                );
            }
            for (dev, map) in &p.device_settings {
                let name = st
                    .devices
                    .iter()
                    .find(|d| &d.info.id == dev)
                    .map(|d| d.display_name.clone())
                    .unwrap_or_else(|| dev.to_string());
                ui.label(RichText::new(name).strong().color(col.text));
                for (k, v) in map {
                    ui.label(
                        RichText::new(format!("   {k}: {v:?}"))
                            .size(12.0)
                            .color(col.muted),
                    );
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(format!("{}  Export…", icon::UPLOAD_SIMPLE)).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{}.json", p.id))
                        .save_file()
                {
                    match embersync_core::config::save_json(&path, &p) {
                        Ok(()) => app.toast("Profile exported"),
                        Err(e) => app.toast_err(e.to_string()),
                    }
                }
                if st.profiles.len() > 1 && ui.button(format!("{}  Delete", icon::TRASH)).clicked() {
                    app.send(Request::DeleteProfile { id: p.id.clone() });
                    app.profiles.selected = None;
                }
            });
            if save {
                app.send(Request::SaveProfile { profile: p.clone() });
            }
        });
    });
}
