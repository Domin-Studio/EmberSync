use crate::app::App;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::ipc::{Request, Response};

#[derive(Default)]
pub struct State {
    diag: Option<String>,
    autostart: Option<bool>,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(ui, &col, "Settings", "");
    egui::ScrollArea::vertical().show(ui, |ui| {
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "General");
            let mut autostart = *app
                .settings
                .autostart
                .get_or_insert_with(crate::platform::start_with_windows);
            if crate::kit::toggle_row(
                ui,
                &col,
                "Start with Windows",
                "Starts only the lightweight background service at sign-in.",
                &mut autostart,
            ) {
                match crate::platform::set_start_with_windows(autostart) {
                    Ok(()) => app.settings.autostart = Some(autostart),
                    Err(e) => app.toast_err(format!("Could not change startup setting: {e}")),
                }
            }
            let mut render = st.render.clone();
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Maximum frame rate for animated effects");
                changed |= ui
                    .add(egui::Slider::new(&mut render.max_fps, 5..=60).suffix(" fps"))
                    .drag_stopped();
            });
            changed |= crate::kit::toggle_row(
                ui,
                &col,
                "Lights off when locked",
                "Turn lighting off while the PC is locked.",
                &mut render.off_when_locked,
            );
            if changed {
                app.send(Request::SetRender { render });
            }
            let mut demo = st.demo_devices;
            if crate::kit::toggle_row(
                ui,
                &col,
                "Demo devices",
                "Show simulated devices to try EmberSync without hardware.",
                &mut demo,
            ) {
                app.send(Request::SetDemoDevices { enabled: demo });
            }
        });
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Appearance");
            let current = app.ui_cfg.theme.clone();
            let themes: Vec<_> = app
                .themes
                .iter()
                .map(|t| (t.theme.id.clone(), t.theme.name.clone(), t.dir.is_some()))
                .collect();
            ui.horizontal_wrapped(|ui| {
                for (id, name, installed) in themes {
                    if ui.selectable_label(id == current, &name).clicked() && id != current {
                        app.apply_theme(&id, installed);
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Reset to Ember Dark").clicked() {
                    app.apply_theme(embersync_theme::DEFAULT_THEME, false);
                }
                ui.label(
                    RichText::new(
                        "If a theme ever makes the window unreadable, start EmberSync with --reset-theme.",
                    )
                    .size(11.5)
                    .color(col.muted),
                );
            });
            for e in app.theme_errors.clone() {
                ui.label(
                    RichText::new(format!("{}  Skipped invalid theme: {e}", icon::WARNING))
                        .color(col.warning),
                );
            }
        });
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Diagnostics");
            ui.horizontal(|ui| {
                if ui.button("Generate report").clicked()
                    && let Some(Response::Diagnostics { report }) = app.call(Request::GetDiagnostics)
                {
                    app.settings.diag = Some(report);
                }
                if ui
                    .button(format!("{}  Open logs folder", icon::FOLDER_OPEN))
                    .clicked()
                {
                    crate::platform::open_folder(&embersync_core::paths::logs_dir());
                }
                if ui
                    .button(format!("{}  Restart service", icon::ARROWS_CLOCKWISE))
                    .clicked()
                {
                    crate::platform::restart_service();
                    app.toast("Service restarted");
                }
            });
            if let Some(r) = app.settings.diag.clone() {
                ui.horizontal(|ui| {
                    if ui.button(format!("{}  Copy", icon::COPY)).clicked() {
                        ui.ctx().copy_text(r.clone());
                        app.toast("Report copied");
                    }
                    if ui.button(format!("{}  Save…", icon::FLOPPY_DISK)).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name("embersync-diagnostics.txt")
                            .save_file()
                    {
                        let _ = std::fs::write(path, &r);
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .id_salt("diag")
                    .show(ui, |ui| {
                        ui.label(RichText::new(r).monospace().size(12.0));
                    });
                ui.label(
                    RichText::new("The report stays on your PC. EmberSync never uploads anything.")
                        .size(11.5)
                        .color(col.muted),
                );
            }
        });
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "About");
            ui.label(format!(
                "EmberSync {} (UI) · service {}",
                embersync_core::APP_VERSION,
                st.service_version
            ));
            ui.label(
                RichText::new("Free and open source (MIT OR Apache-2.0). No account, no telemetry, no ads.")
                    .color(col.muted),
            );
            ui.horizontal(|ui| {
                if ui.link("Source code on GitHub").clicked() {
                    crate::platform::open_url("https://github.com/Domin-Studio/EmberSync");
                }
                if ui.link("Report a problem").clicked() {
                    crate::platform::open_url("https://github.com/Domin-Studio/EmberSync/issues/new");
                }
            });
            ui.add_space(6.0);
            if ui
                .button(
                    RichText::new(format!("{}  Quit EmberSync (stop lighting service)", icon::POWER))
                        .color(col.danger),
                )
                .clicked()
            {
                app.call(Request::Shutdown);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    });
}
