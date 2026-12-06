//! Profiles: a lighting look plus the device settings chosen with it, switched by hand or
//! automatically when an app comes to the front.

use crate::app::{App, Page};
use crate::kit;
use crate::pages::devices::kind_icon;
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::device::DeviceId;
use embersync_core::ipc::{Request, ServiceState};
use embersync_core::profile::Profile;
use embersync_core::settings::{SettingDescriptor, SettingKind, SettingValue};

#[derive(Default)]
pub struct State {
    selected: Option<String>,
    new_exe: String,
    /// `Some` while the "new profile" name field is open.
    creating: Option<String>,
    /// Profile id waiting for a second click to confirm deletion.
    confirm_delete: Option<String>,
}

/// "polling_rate" → "Polling rate".
fn humanize(key: &str) -> String {
    let s = key.replace(['_', '-'], " ");
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// A device setting as the user would say it, e.g. ("DPI stages", "400 · 800 · 1600 (active 800)").
pub fn describe_setting(
    desc: Option<&SettingDescriptor>,
    key: &str,
    value: &SettingValue,
) -> (String, String) {
    let label = desc.map(|d| d.label.clone()).unwrap_or_else(|| humanize(key));
    let v = match (value, desc.map(|d| &d.kind)) {
        (SettingValue::Bool(b), _) => if *b { "On" } else { "Off" }.to_string(),
        (SettingValue::Int(v), Some(SettingKind::Choice { options })) => options
            .iter()
            .find(|o| o.value == *v)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| v.to_string()),
        (SettingValue::Int(v), Some(SettingKind::Range { unit, .. })) if !unit.is_empty() => {
            format!("{v} {unit}")
        }
        (SettingValue::Int(v), _) => v.to_string(),
        (SettingValue::Text(t), _) => t.clone(),
        (SettingValue::Color(c), _) => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
        (SettingValue::DpiStages(d), _) => {
            let stages: Vec<String> = d.stages.iter().map(|s| s.to_string()).collect();
            match d.stages.get(d.active as usize) {
                Some(a) => format!("{} (active {a})", stages.join(" · ")),
                None => stages.join(" · "),
            }
        }
    };
    (label, v)
}

fn effect_name(app: &App, id: &str) -> String {
    app.effects
        .iter()
        .find(|e| e.id == id)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| {
            // Unknown (e.g. plugin not installed): show the last part, not a raw id.
            humanize(id.rsplit(['/', ':']).next().unwrap_or(id))
        })
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    if app
        .profiles
        .selected
        .as_ref()
        .is_none_or(|s| !st.profiles.iter().any(|p| &p.id == s))
    {
        app.profiles.selected = Some(st.active_profile.clone());
    }

    // ------------------------------------------------------------ toolbar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("A profile is a lighting look plus the device settings you chose with it (DPI, polling rate…).")
                .color(col.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::primary(ui, &col, &format!("{}  New profile", icon::PLUS)).clicked() {
                app.profiles.creating = Some(String::new());
            }
            if kit::ghost(ui, &col, &format!("{}  Import…", icon::DOWNLOAD_SIMPLE)).clicked() {
                import(app);
            }
        });
    });
    ui.add_space(10.0);

    if let Some(mut name) = app.profiles.creating.clone() {
        let mut done = false;
        kit::card_frame(&col, true).inner_margin(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("New profile from the current lighting and settings").color(col.text));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut name)
                        .hint_text("Name, e.g. Streaming")
                        .desired_width(220.0),
                );
                r.request_focus();
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (kit::primary(ui, &col, "Create").clicked() || enter) && !name.trim().is_empty() {
                    create(app, &st, name.trim());
                    done = true;
                }
                if kit::ghost(ui, &col, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    done = true;
                }
            });
        });
        app.profiles.creating = if done { None } else { Some(name) };
        ui.add_space(10.0);
    }

    ui.horizontal_top(|ui| {
        let list_w = (ui.available_width() * 0.42).clamp(320.0, 460.0);
        ui.allocate_ui_with_layout(
            vec2(list_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(list_w);
                egui::ScrollArea::vertical()
                    .id_salt("profiles-list")
                    .show(ui, |ui| {
                        for p in &st.profiles {
                            profile_card(app, ui, &col, &st, p);
                            ui.add_space(8.0);
                        }
                    });
            },
        );
        ui.add_space(14.0);
        ui.vertical(|ui| {
            if let Some(p) = st
                .profiles
                .iter()
                .find(|p| Some(&p.id) == app.profiles.selected.as_ref())
                .cloned()
            {
                egui::ScrollArea::vertical()
                    .id_salt("profile-detail")
                    .show(ui, |ui| inspector(app, ui, &col, &st, p));
            }
        });
    });
}

fn profile_card(
    app: &mut App,
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    st: &ServiceState,
    p: &Profile,
) {
    let active = p.id == st.active_profile;
    let selected = app.profiles.selected.as_deref() == Some(&p.id);
    let resp = kit::card_frame(col, selected)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // Live thumbnail of the profile's look (dimmed by its brightness).
                let (r, _) = ui.allocate_exact_size(vec2(108.0, 48.0), Sense::hover());
                let spec = p.lighting.base.clone();
                if p.lighting.brightness == 0 || spec.effect == "builtin:off" {
                    ui.painter().rect_filled(r, 8.0, col.surface_alt);
                    ui.painter().text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::MOON,
                        egui::FontId::proportional(18.0),
                        col.muted,
                    );
                } else if let Some(colors) = app.previews.render(&format!("profile-{}", p.id), &spec, 12, 4) {
                    // Hint at the brightness without hiding the look.
                    let k = 0.35 + 0.65 * p.lighting.brightness as f32 / 100.0;
                    let colors: Vec<_> = colors.iter().map(|c| c.scale(k)).collect();
                    kit::led_panel(ui.painter(), r, 12, 4, &colors, col.surface_alt);
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&p.name).font(kit::semibold(15.0)).color(col.text));
                        if active {
                            kit::chip(ui, col, &format!("{}  Active", icon::CHECK), true);
                        }
                    });
                    let mut sub = format!(
                        "{} · {} %",
                        effect_name(app, &p.lighting.base.effect),
                        p.lighting.brightness
                    );
                    let n: usize = p.device_settings.values().map(|m| m.len()).sum();
                    if n > 0 {
                        sub += &format!(" · {n} device setting{}", if n == 1 { "" } else { "s" });
                    }
                    ui.label(RichText::new(sub).size(12.0).color(col.muted));
                    if !p.auto_activate_for.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "{}  Auto: {}",
                                icon::LIGHTNING,
                                p.auto_activate_for.join(", ")
                            ))
                            .size(11.5)
                            .color(col.muted),
                        );
                    }
                });
                if !active {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if kit::ghost(ui, col, "Activate").clicked() {
                            app.send(Request::ActivateProfile { id: p.id.clone() });
                        }
                    });
                }
            });
        })
        .response;
    if resp.interact(Sense::click()).clicked() {
        app.profiles.selected = Some(p.id.clone());
        app.profiles.confirm_delete = None;
    }
}

fn inspector(
    app: &mut App,
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    st: &ServiceState,
    mut p: Profile,
) {
    let active = p.id == st.active_profile;
    let mut save = false;
    kit::card_frame(col, false).inner_margin(18.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut p.name)
                    .font(kit::semibold(18.0))
                    .desired_width(260.0)
                    .hint_text("Profile name"),
            );
            save |= r.lost_focus() && !p.name.trim().is_empty();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if active {
                    kit::chip(ui, col, &format!("{}  Active", icon::CHECK), true);
                } else if kit::primary(ui, col, &format!("{}  Activate", icon::PLAY)).clicked() {
                    app.send(Request::ActivateProfile { id: p.id.clone() });
                }
            });
        });

        // ---------------------------------------------------- lighting
        ui.add_space(14.0);
        kit::overline(ui, col, "Lighting");
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::SPARKLE).size(16.0).color(col.accent));
            ui.label(RichText::new(effect_name(app, &p.lighting.base.effect)).font(kit::semibold(14.0)).color(col.text));
            let n = p.lighting.overrides.len();
            if n > 0 {
                ui.label(
                    RichText::new(format!("+ {n} per-device override{}", if n == 1 { "" } else { "s" }))
                        .size(12.0)
                        .color(col.muted),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if active { "Change effect" } else { "Activate & change effect" };
                if kit::ghost(ui, col, &format!("{}  {label}", icon::PENCIL_SIMPLE)).clicked() {
                    if !active {
                        app.send(Request::ActivateProfile { id: p.id.clone() });
                    }
                    app.go(Page::Effects);
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::SUN).size(16.0).color(col.muted));
            let mut b = p.lighting.brightness;
            let r = ui.add(egui::Slider::new(&mut b, 0..=100).suffix(" %"));
            if r.changed() {
                p.lighting.brightness = b;
            }
            save |= r.drag_stopped() || (r.changed() && !r.dragged());
        });

        // ---------------------------------------------------- auto switch
        ui.add_space(16.0);
        kit::overline(ui, col, "Switch automatically");
        ui.label(
            RichText::new("When one of these apps is in front, this profile turns on. Afterwards EmberSync returns to the profile you chose.")
                .size(12.0)
                .color(col.muted),
        );
        ui.add_space(4.0);
        let mut remove = None;
        if !p.auto_activate_for.is_empty() {
            ui.horizontal_wrapped(|ui| {
            for (i, exe) in p.auto_activate_for.iter().enumerate() {
                if kit::chip(ui, col, &format!("{exe}  {}", icon::X), false).on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            }
        });
        }
        if let Some(i) = remove {
            p.auto_activate_for.remove(i);
            save = true;
        }
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut app.profiles.new_exe).hint_text("Program, e.g. cs2.exe").desired_width(220.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (kit::ghost(ui, col, &format!("{}  Add", icon::PLUS)).clicked() || enter) && !app.profiles.new_exe.trim().is_empty() {
                let mut exe: String = app
                    .profiles
                    .new_exe
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
                    .take(64)
                    .collect();
                if !exe.to_ascii_lowercase().ends_with(".exe") {
                    exe.push_str(".exe");
                }
                if !p.auto_activate_for.iter().any(|e| e.eq_ignore_ascii_case(&exe)) {
                    p.auto_activate_for.push(exe);
                    save = true;
                }
                app.profiles.new_exe.clear();
            }
        });

        // ---------------------------------------------------- device settings
        ui.add_space(16.0);
        kit::overline(ui, col, "Device settings");
        if p.device_settings.is_empty() {
            ui.label(
                RichText::new("None yet. Change a setting on the Devices page while this profile is active and it's remembered here.")
                    .size(12.0)
                    .color(col.muted),
            );
        }
        let mut forget: Option<(DeviceId, String)> = None;
        for (dev, map) in &p.device_settings {
            let entry = st.devices.iter().find(|d| &d.info.id == dev);
            ui.add_space(6.0);
            ui.horizontal(|ui| match entry {
                Some(d) => {
                    ui.label(RichText::new(kind_icon(d.info.kind)).size(16.0).color(col.accent));
                    ui.label(RichText::new(&d.display_name).font(kit::semibold(13.5)).color(col.text));
                }
                None => {
                    ui.label(RichText::new(icon::PLUG).size(16.0).color(col.muted));
                    ui.label(RichText::new("Device not connected").font(kit::semibold(13.5)).color(col.muted))
                        .on_hover_text(dev.to_string());
                }
            });
            egui::Grid::new(("profile-settings", dev.as_str())).num_columns(3).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
                for (k, v) in map {
                    let desc = entry.and_then(|d| d.info.settings.iter().find(|s| &s.key == k));
                    let (label, value) = describe_setting(desc, k, v);
                    ui.label(RichText::new(format!("    {label}")).size(12.5).color(col.muted));
                    ui.label(RichText::new(value).size(12.5).color(col.text));
                    if ui
                        .add(egui::Button::new(RichText::new(icon::X).size(13.0).color(col.muted)).frame(false))
                        .on_hover_text("Stop applying this setting with this profile")
                        .clicked() {
                        forget = Some((dev.clone(), k.clone()));
                    }
                    ui.end_row();
                }
            });
        }
        if let Some((dev, k)) = forget {
            if let Some(m) = p.device_settings.get_mut(&dev) {
                m.remove(&k);
                if m.is_empty() {
                    p.device_settings.remove(&dev);
                }
            }
            save = true;
        }

        // ---------------------------------------------------- actions
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if kit::ghost(ui, col, &format!("{}  Duplicate", icon::COPY)).clicked() {
                let mut copy = p.clone();
                copy.name = format!("{} copy", p.name);
                copy.id = unique_id(st, &Profile::sanitize_id(&copy.name));
                copy.auto_activate_for.clear();
                app.profiles.selected = Some(copy.id.clone());
                app.send(Request::SaveProfile { profile: copy });
            }
            if kit::ghost(ui, col, &format!("{}  Export…", icon::UPLOAD_SIMPLE)).clicked()
                && let Some(path) = rfd::FileDialog::new().set_file_name(format!("{}.json", p.id)).save_file()
            {
                match embersync_core::config::save_json(&path, &p) {
                    Ok(()) => app.toast("Profile exported"),
                    Err(e) => app.toast_err(e.to_string()),
                }
            }
            if st.profiles.len() > 1 {
                let confirming = app.profiles.confirm_delete.as_deref() == Some(&p.id);
                let text = if confirming { "Click again to delete" } else { "Delete" };
                let r = ui.add(egui::Button::new(RichText::new(format!("{}  {text}", icon::TRASH)).color(col.danger)).frame(false));
                if r.clicked() {
                    if confirming {
                        app.send(Request::DeleteProfile { id: p.id.clone() });
                        app.profiles.selected = None;
                        app.profiles.confirm_delete = None;
                    } else {
                        app.profiles.confirm_delete = Some(p.id.clone());
                    }
                }
            }
        });
    });
    if save {
        app.send(Request::SaveProfile { profile: p });
    }
}

fn unique_id(st: &ServiceState, base: &str) -> String {
    let base = if base.is_empty() { "profile" } else { base };
    let mut id = base.to_string();
    let mut n = 2;
    while st.profiles.iter().any(|p| p.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn create(app: &mut App, st: &ServiceState, name: &str) {
    let base = st.profiles.iter().find(|p| p.id == st.active_profile).cloned();
    let mut p = Profile::new(
        &unique_id(st, &Profile::sanitize_id(name)),
        name,
        st.lighting.clone(),
    );
    if let Some(b) = base {
        p.device_settings = b.device_settings;
    }
    app.profiles.selected = Some(p.id.clone());
    app.send(Request::SaveProfile { profile: p });
    app.toast(format!("Profile '{name}' created"));
}

fn import(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("EmberSync profile", &["json"])
        .pick_file()
    else {
        return;
    };
    match std::fs::read(&path)
        .ok()
        .filter(|b| b.len() < 512 * 1024)
        .and_then(|b| serde_json::from_slice::<Profile>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
    {
        Some(p) => {
            app.profiles.selected = Some(p.id.clone());
            app.send(Request::SaveProfile { profile: p });
            app.toast("Profile imported");
        }
        None => app.toast_err("That file is not a valid EmberSync profile."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embersync_core::settings::{ChoiceOption, DpiStages, SettingGroup};

    fn desc(kind: SettingKind) -> SettingDescriptor {
        SettingDescriptor {
            key: "k".into(),
            label: "Polling rate".into(),
            group: SettingGroup::Performance,
            kind,
            help: String::new(),
            stored_on_device: false,
            readable: false,
        }
    }

    #[test]
    fn settings_read_like_words() {
        let d = desc(SettingKind::Choice {
            options: vec![ChoiceOption {
                value: 1000,
                label: "1000 Hz".into(),
            }],
        });
        assert_eq!(
            describe_setting(Some(&d), "polling_rate", &SettingValue::Int(1000)),
            ("Polling rate".into(), "1000 Hz".into())
        );
        let dpi = SettingValue::DpiStages(DpiStages {
            stages: vec![800, 1600],
            active: 0,
        });
        assert_eq!(
            describe_setting(None, "dpi_stages", &dpi),
            ("Dpi stages".into(), "800 · 1600 (active 800)".into())
        );
        assert_eq!(
            describe_setting(None, "hw_brightness", &SettingValue::Bool(true)).1,
            "On"
        );
    }
}
