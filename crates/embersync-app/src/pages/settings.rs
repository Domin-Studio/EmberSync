use crate::app::App;
use crate::kit;
use crate::style::c;
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::ipc::{Request, Response};

#[derive(Default)]
pub struct State {
    diag: Option<String>,
    autostart: Option<bool>,
    confirm_quit: bool,
    page: usize,
    confirm_reset: bool,
}

/// Frame-rate choices for animated effects and for RAM (whose frames cost CPU, see performance.md).
const FPS: [(u8, &str); 3] = [
    (15, "15 fps · light"),
    (30, "30 fps · smooth"),
    (60, "60 fps · fluid"),
];
const RAM_FPS: [(u8, &str); 3] = [
    (2, "Eco · 2 fps"),
    (5, "Balanced · 5 fps"),
    (10, "Smooth · 10 fps"),
];

fn section(
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    glyph: &str,
    title: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    kit::card_frame(col, false).inner_margin(18.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(glyph).size(18.0).color(col.accent));
            ui.label(RichText::new(title).font(kit::semibold(15.0)).color(col.text));
        });
        ui.add_space(10.0);
        add(ui);
    });
    ui.add_space(12.0);
}

/// A labelled row with a control on the right.
fn row(
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    label: &str,
    help: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            // Leave room for the control on the right so long help text wraps instead of overlapping.
            ui.set_max_width((ui.available_width() - 380.0).max(200.0));
            ui.label(RichText::new(label).color(col.text));
            if !help.is_empty() {
                ui.label(RichText::new(help).size(11.5).color(col.muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.add_space(8.0);
}

/// Index into `choices` for `value` (nearest if not listed), and the labels.
fn pick(choices: &[(u8, &'static str)], value: u8) -> (usize, Vec<&'static str>) {
    let i = choices
        .iter()
        .enumerate()
        .min_by_key(|(_, (f, _))| (*f as i32 - value as i32).abs())
        .map(|(i, _)| i)
        .unwrap_or(0);
    (i, choices.iter().map(|(_, l)| *l).collect())
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            vec2(200.0, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(200.0);
                for (i, (glyph, name)) in PAGES.iter().enumerate() {
                    let sel = app.settings.page == i;
                    if crate::app::nav_item(ui, &col, glyph, name, sel).clicked() {
                        app.settings.page = i;
                    }
                }
            },
        );
        ui.add_space(12.0);
        let page = app.settings.page;
        ui.vertical(|ui| {
        egui::ScrollArea::vertical().id_salt("settings").show(ui, |ui| {
        // ------------------------------------------------ general
        if page == 0 {
        section(ui, &col, icon::SLIDERS_HORIZONTAL, "General", |ui| {
            let mut autostart = *app
                .settings
                .autostart
                .get_or_insert_with(crate::platform::start_with_windows);
            if kit::toggle_row(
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
            let mut changed = kit::toggle_row(
                ui,
                &col,
                "Lights off when locked",
                "Turns lighting off while the PC is locked and back on when you sign in.",
                &mut render.off_when_locked,
            );
            let mut demo = st.demo_devices;
            if kit::toggle_row(
                ui,
                &col,
                "Demo devices",
                "Show simulated devices to try EmberSync without hardware.",
                &mut demo,
            ) {
                app.send(Request::SetDemoDevices { enabled: demo });
            }
            ui.add_space(6.0);
            row(
                ui,
                &col,
                "Animation frame rate",
                "Upper limit for moving effects. Static colours use no CPU at all.",
                |ui| {
                    let (sel, labels) = pick(&FPS, render.max_fps);
                    if let Some(i) = kit::segmented(ui, &col, &labels, sel) {
                        render.max_fps = FPS[i].0;
                        changed = true;
                    }
                },
            );
            if st.ram_lighting {
                row(
                    ui,
                    &col,
                    "RAM lighting refresh",
                    "Each RAM frame keeps a CPU core busy for a few milliseconds. Eco suits slow effects.",
                    |ui| {
                        let (sel, labels) = pick(&RAM_FPS, render.ram_fps);
                        if let Some(i) = kit::segmented(ui, &col, &labels, sel) {
                            render.ram_fps = RAM_FPS[i].0;
                            changed = true;
                        }
                    },
                );
            }
            if changed {
                app.send(Request::SetRender { render });
            }
        });
        }

        // ------------------------------------------------ appearance
        if page == 1 {
        section(ui, &col, icon::PALETTE, "Appearance", |ui| {
            let current = app.ui_cfg.theme.clone();
            let themes: Vec<_> = app
                .themes
                .iter()
                .map(|t| (t.theme.clone(), t.dir.is_some()))
                .collect();
            let tile = vec2(168.0, 120.0);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    for (t, installed) in themes {
                        let selected = t.id == current;
                        let (rect, resp) = ui.allocate_exact_size(tile, Sense::click());
                        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
                        let p = ui.painter();
                        let pal = &t.palette;
                        // Mini window: sidebar, page, a card with text lines and the accent bar.
                        let win = egui::Rect::from_min_size(rect.min, vec2(tile.x, 92.0));
                        p.rect_filled(win, 10.0, c(pal.background));
                        let side = egui::Rect::from_min_size(win.min, vec2(38.0, win.height()));
                        p.rect_filled(
                            side,
                            egui::CornerRadius {
                                nw: 10,
                                sw: 10,
                                ne: 0,
                                se: 0,
                            },
                            c(pal.sidebar),
                        );
                        for i in 0..3 {
                            let y = win.top() + 16.0 + i as f32 * 14.0;
                            let fill = if i == 0 {
                                c(pal.accent)
                            } else {
                                c(pal.text_muted).gamma_multiply(0.6)
                            };
                            p.rect_filled(
                                egui::Rect::from_min_size(egui::pos2(side.left() + 8.0, y), vec2(22.0, 5.0)),
                                2.0,
                                fill,
                            );
                        }
                        let card = egui::Rect::from_min_size(
                            win.min + vec2(48.0, 14.0),
                            vec2(win.width() - 60.0, 62.0),
                        );
                        p.rect_filled(card, 6.0, c(pal.surface));
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                card.min + vec2(10.0, 10.0),
                                vec2(card.width() * 0.6, 6.0),
                            ),
                            3.0,
                            c(pal.text),
                        );
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                card.min + vec2(10.0, 22.0),
                                vec2(card.width() * 0.4, 5.0),
                            ),
                            2.0,
                            c(pal.text_muted),
                        );
                        let bar = egui::Rect::from_min_size(
                            card.min + vec2(10.0, 40.0),
                            vec2(card.width() - 20.0, 12.0),
                        );
                        if t.components.accent_gradient {
                            kit::gradient_rect(p, bar, &[c(pal.accent), c(pal.accent_2), c(pal.accent_3)]);
                        } else {
                            p.rect_filled(bar, 4.0, c(pal.accent));
                        }
                        let stroke = if selected {
                            egui::Stroke::new(2.0, col.accent)
                        } else {
                            egui::Stroke::new(1.0, col.border.gamma_multiply(1.0 + hover))
                        };
                        p.rect_stroke(win, 10.0, stroke, egui::StrokeKind::Outside);
                        let name = if selected {
                            format!("{}  {}", icon::CHECK_CIRCLE, t.name)
                        } else {
                            t.name.clone()
                        };
                        p.text(
                            egui::pos2(rect.left() + 2.0, win.bottom() + 15.0),
                            egui::Align2::LEFT_CENTER,
                            name,
                            if selected {
                                kit::semibold(13.0)
                            } else {
                                egui::FontId::proportional(13.0)
                            },
                            if selected { col.text } else { col.muted },
                        );
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !selected {
                            app.apply_theme(&t.id, installed);
                        }
                    }
                },
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if kit::ghost(
                    ui,
                    &col,
                    &format!("{}  More themes in the Marketplace", icon::STOREFRONT),
                )
                .clicked()
                {
                    app.go(crate::app::Page::Marketplace);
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
        }
        if page == 2 {
            privacy(ui, &col);
        }

        // ------------------------------------------------ diagnostics
        if page == 3 {
        section(ui, &col, icon::STETHOSCOPE, "Diagnostics", |ui| {
            ui.horizontal(|ui| {
                if kit::ghost(ui, &col, &format!("{}  Generate report", icon::FILE_TEXT)).clicked()
                    && let Some(Response::Diagnostics { report }) = app.call(Request::GetDiagnostics)
                {
                    app.settings.diag = Some(report);
                }
                if kit::ghost(ui, &col, &format!("{}  Open logs folder", icon::FOLDER_OPEN)).clicked() {
                    crate::platform::open_folder(&embersync_core::paths::logs_dir());
                }
                if kit::ghost(ui, &col, &format!("{}  Restart service", icon::ARROWS_CLOCKWISE)).clicked() {
                    crate::platform::restart_service();
                    app.toast("Service restarted");
                }
                let text = if app.settings.confirm_reset { "Click again to reset everything" } else { "Reset all settings" };
                let r = ui.add(egui::Button::new(RichText::new(format!("{}  {text}", icon::ARROW_COUNTER_CLOCKWISE)).color(col.danger)).frame(false));
                if r.on_hover_text("Profiles, layout, effects, fan control and appearance go back to defaults. The previous settings are kept as a .bak file.").clicked() {
                    if app.settings.confirm_reset {
                        app.settings.confirm_reset = false;
                        if app.send(Request::ResetSettings) {
                            let declined = app.ui_cfg.ram_setup_declined;
                            app.ui_cfg = crate::style::UiConfig { ram_setup_declined: declined, ..Default::default() };
                            app.ui_cfg.save();
                            app.apply_theme(embersync_theme::DEFAULT_THEME, false);
                            app.toast("Settings reset to defaults");
                        }
                    } else {
                        app.settings.confirm_reset = true;
                    }
                }
            });
            if let Some(r) = app.settings.diag.clone() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if kit::ghost(ui, &col, &format!("{}  Copy", icon::COPY)).clicked() {
                        ui.ctx().copy_text(r.clone());
                        app.toast("Report copied");
                    }
                    if kit::ghost(ui, &col, &format!("{}  Save…", icon::FLOPPY_DISK)).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name("embersync-diagnostics.txt")
                            .save_file()
                    {
                        let _ = std::fs::write(path, &r);
                    }
                });
                egui::Frame::new()
                    .fill(col.surface_alt)
                    .corner_radius(8.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .id_salt("diag")
                            .show(ui, |ui| {
                                ui.label(RichText::new(r).monospace().size(12.0).color(col.text));
                            });
                    });
                ui.label(
                    RichText::new("The report stays on your PC. EmberSync never uploads anything.")
                        .size(11.5)
                        .color(col.muted),
                );
            }
        });
        }

        // ------------------------------------------------ about
        if page == 4 {
        section(ui, &col, icon::INFO, "About", |ui| {
            ui.horizontal(|ui| {
                crate::widgets::logo(ui, 40.0);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("EmberSync")
                            .font(kit::semibold(16.0))
                            .color(col.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "App {} · service {} · by Domin Studio",
                            embersync_core::APP_VERSION,
                            st.service_version
                        ))
                        .size(12.0)
                        .color(col.muted),
                    );
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Free and open source (MIT OR Apache-2.0). No account, no telemetry, no ads.")
                    .color(col.muted),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if kit::ghost(ui, &col, &format!("{}  Source code", icon::GITHUB_LOGO)).clicked() {
                    crate::platform::open_url("https://github.com/Domin-Studio/EmberSync");
                }
                if kit::ghost(ui, &col, &format!("{}  Report a problem", icon::BUG)).clicked() {
                    crate::platform::open_url("https://github.com/Domin-Studio/EmberSync/issues/new");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if app.settings.confirm_quit {
                        "Click again to quit"
                    } else {
                        "Quit EmberSync"
                    };
                    let r = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  {text}", icon::POWER)).color(col.danger),
                        )
                        .frame(false),
                    );
                    if r.on_hover_text("Stops the lighting service; devices keep their last colours")
                        .clicked()
                    {
                        if app.settings.confirm_quit {
                            app.call(Request::Shutdown);
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            app.settings.confirm_quit = true;
                        }
                    }
                });
            });
        });
        }
    });
    });
    });
}

/// Settings categories (left list).
const PAGES: [(&str, &str); 5] = [
    (icon::SLIDERS_HORIZONTAL, "General"),
    (icon::PALETTE, "Appearance"),
    (icon::SHIELD_CHECK, "Privacy"),
    (icon::STETHOSCOPE, "Diagnostics"),
    (icon::INFO, "About"),
];

/// What EmberSync does and doesn't do with your data and your PC.
fn privacy(ui: &mut egui::Ui, col: &crate::style::Colors) {
    section(ui, col, icon::SHIELD_CHECK, "Privacy", |ui| {
        for (glyph, title, text) in [
            (
                icon::USER_CIRCLE_MINUS,
                "No account",
                "EmberSync works fully without signing in. There is no account system.",
            ),
            (
                icon::CHART_BAR,
                "No telemetry",
                "No usage statistics, crash reports or analytics are collected or sent.",
            ),
            (
                icon::GLOBE,
                "Network only on request",
                "The app only goes online when you open the Marketplace, and only to GitHub. The background service never uses the network (except WLED controllers you add).",
            ),
            (
                icon::MICROPHONE_SLASH,
                "Audio and screen",
                "Audio and screen effects analyse what's playing in memory, only while such an effect runs. Nothing is recorded; the microphone is never used.",
            ),
            (
                icon::CPU,
                "Hardware access",
                "Elevated access is used only by the small RAM/fan helper you approved once, through the signed PawnIO driver, with write allow-lists.",
            ),
            (
                icon::FOLDER,
                "Your files",
                "Settings, profiles and logs stay in your user folder. Diagnostic reports are only created when you ask, and stay on your PC.",
            ),
        ] {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(glyph).size(20.0).color(col.accent));
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).font(kit::semibold(13.5)).color(col.text));
                    ui.label(RichText::new(text).size(12.5).color(col.muted));
                });
            });
            ui.add_space(8.0);
        }
    });
}
