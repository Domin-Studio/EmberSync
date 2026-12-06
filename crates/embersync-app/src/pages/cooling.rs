//! Cooling: motherboard temperatures and fans, with optional fan control (owner-approved, with
//! hard safety limits enforced in the elevated helper and the hardware write guard).

use crate::app::App;
use crate::kit;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;
use embersync_core::fans::{EMERGENCY_C, FanMode, Preset};
use embersync_core::ipc::{FanReading, Request};
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    /// Fixed-duty slider values while dragging (sent when released).
    fixed: HashMap<String, u8>,
    show_empty: bool,
    /// Curve points being dragged (saved when the drag ends).
    editing: HashMap<String, Vec<(f32, u8)>>,
}

/// Minimum duty per header, mirrored from the helper so the slider can't go lower.
fn min_pct(fan: &str) -> u8 {
    if fan == "CPUFAN" { 40 } else { 30 }
}

fn friendly(fan: &str) -> String {
    match fan {
        "CPUFAN" => "CPU fan".into(),
        "SYSFAN" => "System fan".into(),
        f if f.starts_with("AUXFAN") => format!(
            "Fan header {}",
            f.trim_start_matches("AUXFAN")
                .parse::<u8>()
                .map(|n| n + 2)
                .unwrap_or(0)
        ),
        f => f.into(),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    let Some(hw) = st.hw_sensors.clone() else {
        kit::card_frame(&col, false).inner_margin(22.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                kit::icon_tile(ui, &col, icon::FAN, 44.0, col.muted);
                ui.vertical(|ui| {
                    ui.label(RichText::new("No motherboard sensors yet").font(kit::semibold(16.0)).color(col.text));
                    ui.label(
                        RichText::new(
                            "Temperatures and fans come from your motherboard's monitoring chip through EmberSync's hardware helper \
                             (the same one-time setup as RAM lighting). If it's set up, readings appear within a few seconds; \
                             if your board uses a chip EmberSync doesn't support yet, nothing is read.",
                        )
                        .color(col.muted),
                    );
                });
            });
        });
        return;
    };
    let cpu = hw
        .temps
        .iter()
        .find(|t| t.name == "CPU" || t.name == "CPU socket")
        .map(|t| t.celsius);

    ui.label(
        RichText::new(format!(
            "Live readings from your motherboard ({}). Fans you don't change stay under BIOS control.",
            hw.chip
        ))
        .color(col.muted),
    );
    ui.add_space(10.0);

    // ------------------------------------------------ temperatures
    ui.with_layout(
        egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for t in &hw.temps {
                let hot = t.celsius >= 80.0;
                kit::card_frame(&col, false)
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_min_width(170.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon::THERMOMETER).size(26.0).color(if hot {
                                col.danger
                            } else {
                                col.accent
                            }));
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("{:.0} °C", t.celsius))
                                        .font(kit::semibold(22.0))
                                        .color(col.text),
                                );
                                ui.label(RichText::new(&t.name).size(12.0).color(col.muted));
                            });
                        });
                    });
            }
        },
    );
    ui.add_space(14.0);

    // ------------------------------------------------ fans
    let (active, empty): (Vec<&FanReading>, Vec<&FanReading>) = hw
        .fans
        .iter()
        .partition(|f| f.rpm.is_some_and(|r| r > 0) || f.controlled || st.fan_modes.contains_key(&f.name));
    kit::overline(ui, &col, "Fans");
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("cooling").show(ui, |ui| {
        for f in &active {
            fan_card(app, ui, &col, &st.fan_modes, f, cpu);
            ui.add_space(10.0);
        }
        if !empty.is_empty() {
            ui.horizontal(|ui| {
                let label = format!(
                    "{}  {} empty header{} (0 rpm)",
                    if app.cooling.show_empty { icon::CARET_DOWN } else { icon::CARET_RIGHT },
                    empty.len(),
                    if empty.len() == 1 { "" } else { "s" }
                );
                if ui.add(egui::Button::new(RichText::new(label).color(col.muted)).frame(false)).clicked() {
                    app.cooling.show_empty = !app.cooling.show_empty;
                }
            });
            if app.cooling.show_empty {
                for f in &empty {
                    fan_card(app, ui, &col, &st.fan_modes, f, cpu);
                    ui.add_space(10.0);
                }
            }
        }
        ui.add_space(6.0);
        kit::card_frame(&col, false).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::SHIELD_CHECK).size(18.0).color(col.accent));
                ui.label(RichText::new("Safety limits").font(kit::semibold(13.5)).color(col.text));
            });
            for line in [
                "The CPU fan never runs below 40 % and other fans never below 30 %, even if a curve asks for less.".to_string(),
                format!("If the CPU reaches {EMERGENCY_C:.0} °C, every fan EmberSync controls goes to 100 %."),
                "The BIOS takes over again when you choose BIOS, when EmberSync closes, or within 15 seconds if it stops responding.".to_string(),
            ] {
                ui.label(RichText::new(format!("•  {line}")).size(12.0).color(col.muted));
            }
        });
    });
}

fn fan_card(
    app: &mut App,
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    modes: &std::collections::BTreeMap<String, FanMode>,
    f: &FanReading,
    cpu: Option<f32>,
) {
    let mode = modes.get(&f.name).cloned().unwrap_or_default();
    kit::card_frame(col, f.controlled)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // Spin the icon with the fan (slowly; purely decorative, respects the actual rpm).
                kit::icon_tile(
                    ui,
                    col,
                    icon::FAN,
                    44.0,
                    if f.rpm.is_some_and(|r| r > 0) {
                        col.accent
                    } else {
                        col.muted
                    },
                );
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(friendly(&f.name))
                                .font(kit::semibold(15.0))
                                .color(col.text),
                        );
                        ui.label(RichText::new(&f.name).size(11.5).color(col.muted));
                    });
                    let rpm = match f.rpm {
                        Some(0) => "Stopped / not connected".to_string(),
                        Some(r) => format!("{r} rpm"),
                        None => "No reading".to_string(),
                    };
                    ui.label(RichText::new(rpm).font(kit::semibold(18.0)).color(col.text));
                });
                ui.add_space(16.0);
                if let Some(d) = f.duty {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("Duty {d} %")).size(12.0).color(col.muted));
                        let (r, _) = ui.allocate_exact_size(vec2(140.0, 8.0), Sense::hover());
                        ui.painter().rect_filled(r, 4.0, col.surface_alt);
                        let fill =
                            egui::Rect::from_min_size(r.min, vec2(r.width() * d as f32 / 100.0, r.height()));
                        ui.painter().rect_filled(fill, 4.0, col.accent);
                        ui.label(
                            RichText::new(if f.controlled {
                                "Controlled by EmberSync"
                            } else {
                                "Controlled by the BIOS"
                            })
                            .size(11.5)
                            .color(col.muted),
                        );
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let sel = match mode {
                        FanMode::Bios => 0,
                        FanMode::Fixed { .. } => 1,
                        FanMode::Curve { .. } => 2,
                    };
                    let labels = ["BIOS", "Fixed", "Curve"];
                    if let Some(i) = kit::segmented(ui, col, &labels, sel)
                        && i != sel
                    {
                        let new = match i {
                            1 => FanMode::Fixed {
                                percent: f.duty.unwrap_or(60).max(min_pct(&f.name)),
                            },
                            2 => FanMode::Curve {
                                points: Preset::Balanced.points(),
                            },
                            _ => FanMode::Bios,
                        };
                        app.send(Request::SetFanMode {
                            fan: f.name.clone(),
                            mode: new,
                        });
                    }
                });
            });

            match &mode {
                FanMode::Fixed { percent } => {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Speed").color(col.muted));
                        let v = app.cooling.fixed.entry(f.name.clone()).or_insert(*percent);
                        let r = ui.add(egui::Slider::new(v, min_pct(&f.name)..=100).suffix(" %"));
                        if r.drag_stopped() || (r.changed() && !r.dragged()) {
                            let percent = *v;
                            app.send(Request::SetFanMode {
                                fan: f.name.clone(),
                                mode: FanMode::Fixed { percent },
                            });
                        }
                        if !r.dragged() && !r.has_focus() {
                            app.cooling.fixed.insert(f.name.clone(), *percent);
                        }
                        ui.label(
                            RichText::new(format!("minimum {} %", min_pct(&f.name)))
                                .size(11.5)
                                .color(col.muted),
                        );
                    });
                }
                FanMode::Curve { points } => {
                    ui.add_space(10.0);
                    ui.horizontal_top(|ui| {
                        // Edit a working copy while dragging; save it when the drag ends.
                        let mut pts = app
                            .cooling
                            .editing
                            .get(&f.name)
                            .cloned()
                            .unwrap_or_else(|| points.clone());
                        let w = (ui.available_width() - 260.0).max(320.0);
                        let released = curve_editor(ui, col, &f.name, w, &mut pts, cpu, min_pct(&f.name));
                        if released {
                            app.cooling.editing.remove(&f.name);
                            app.send(Request::SetFanMode {
                                fan: f.name.clone(),
                                mode: FanMode::Curve { points: pts.clone() },
                            });
                        } else if pts != *points {
                            app.cooling.editing.insert(f.name.clone(), pts.clone());
                        }
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Follows the CPU temperature").color(col.text));
                            ui.label(
                                RichText::new(match (cpu, mode.duty_for(cpu)) {
                                    (Some(t), Some(d)) => {
                                        format!("Now {t:.0} °C → {} %", d.max(min_pct(&f.name)))
                                    }
                                    _ => "No temperature reading: runs at the curve's top speed".into(),
                                })
                                .size(12.0)
                                .color(col.muted),
                            );
                            ui.add_space(8.0);
                            if Preset::matching(points).is_none() {
                                kit::chip(ui, col, &format!("{}  Custom curve", icon::PENCIL_SIMPLE), true);
                                ui.add_space(6.0);
                            }
                            let current = Preset::matching(points);
                            let labels: Vec<&str> = Preset::ALL.iter().map(|p| p.label()).collect();
                            let sel = current
                                .and_then(|c| Preset::ALL.iter().position(|p| *p == c))
                                .unwrap_or(usize::MAX);
                            if let Some(i) = kit::segmented(ui, col, &labels, sel.min(labels.len())) {
                                app.send(Request::SetFanMode {
                                    fan: f.name.clone(),
                                    mode: FanMode::Curve {
                                        points: Preset::ALL[i].points(),
                                    },
                                });
                            }
                        });
                    });
                }
                FanMode::Bios => {}
            }
        });
}

/// Temperature → duty curve editor. Drag a point to change it (it stays between its neighbours);
/// returns true when a drag ends (time to save). The floor line marks the fan's minimum, the
/// red line the emergency temperature, the white dot where the fan is right now.
fn curve_editor(
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    fan: &str,
    w: f32,
    points: &mut [(f32, u8)],
    cpu: Option<f32>,
    min: u8,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 210.0), Sense::hover());
    let p = ui.painter_at(rect.expand(4.0));
    p.rect_filled(rect, 10.0, col.surface_alt);
    let plot = rect.shrink2(vec2(36.0, 18.0)).translate(vec2(10.0, -4.0));
    let (t0, t1) = (20.0f32, 100.0f32);
    let to = |t: f32, d: f32| {
        egui::pos2(
            plot.left() + (t.clamp(t0, t1) - t0) / (t1 - t0) * plot.width(),
            plot.bottom() - d.clamp(0.0, 100.0) / 100.0 * plot.height(),
        )
    };
    let from = |pos: egui::Pos2| {
        let t = t0 + (pos.x - plot.left()) / plot.width() * (t1 - t0);
        let d = (plot.bottom() - pos.y) / plot.height() * 100.0;
        (t.clamp(t0, t1), d.clamp(0.0, 100.0))
    };
    for d in [0.0, 25.0, 50.0, 75.0, 100.0] {
        let y = to(t0, d).y;
        p.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            Stroke::new(1.0, col.border.gamma_multiply(0.5)),
        );
        p.text(
            egui::pos2(rect.left() + 6.0, y),
            egui::Align2::LEFT_CENTER,
            format!("{d:.0}%"),
            egui::FontId::proportional(10.0),
            col.muted,
        );
    }
    for t in [30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0] {
        p.text(
            to(t, 0.0) + vec2(0.0, 10.0),
            egui::Align2::CENTER_CENTER,
            format!("{t:.0}°"),
            egui::FontId::proportional(10.0),
            col.muted,
        );
    }
    let floor = to(t0, min as f32).y;
    p.line_segment(
        [egui::pos2(plot.left(), floor), egui::pos2(plot.right(), floor)],
        Stroke::new(1.0, col.warning.gamma_multiply(0.6)),
    );
    p.text(
        egui::pos2(plot.right(), floor - 7.0),
        egui::Align2::RIGHT_CENTER,
        format!("minimum {min}%"),
        egui::FontId::proportional(10.0),
        col.warning,
    );
    let ex = to(EMERGENCY_C, 0.0).x;
    p.line_segment(
        [egui::pos2(ex, plot.top()), egui::pos2(ex, plot.bottom())],
        Stroke::new(1.0, col.danger.gamma_multiply(0.7)),
    );
    p.text(
        egui::pos2(ex + 4.0, plot.bottom() - 8.0),
        egui::Align2::LEFT_CENTER,
        format!("{EMERGENCY_C:.0}°: all 100%"),
        egui::FontId::proportional(10.0),
        col.danger,
    );

    // Interaction first, so the drawing below shows the new position this frame.
    let mut released = false;
    let mut active: Option<usize> = None;
    let n = points.len();
    for i in 0..n {
        let c = to(points[i].0, points[i].1 as f32);
        let resp = ui.interact(
            egui::Rect::from_center_size(c, vec2(18.0, 18.0)),
            ui.scope_id().with(("curve", fan, i)),
            Sense::drag(),
        );
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let (t, d) = from(pos);
            let lo = if i == 0 { t0 } else { points[i - 1].0 + 1.0 };
            let hi = if i + 1 == n { t1 } else { points[i + 1].0 - 1.0 };
            points[i] = (t.clamp(lo, hi.max(lo)).round(), d.round() as u8);
            active = Some(i);
        }
        if resp.drag_stopped() {
            released = true;
        }
        if resp.hovered() {
            active = active.or(Some(i));
        }
        resp.on_hover_cursor(egui::CursorIcon::Grab);
    }

    // Curve (flat before the first and after the last point), drawn at the effective duty.
    let mut line = vec![to(t0, points.first().map_or(100.0, |p| p.1.max(min) as f32))];
    line.extend(points.iter().map(|(t, d)| to(*t, (*d).max(min) as f32)));
    line.push(to(t1, points.last().map_or(100.0, |p| p.1.max(min) as f32)));
    p.add(egui::Shape::line(line, Stroke::new(2.5, col.accent)));
    for (i, (t, d)) in points.iter().enumerate() {
        let c = to(*t, *d as f32);
        let big = active == Some(i);
        p.circle_filled(c, if big { 8.0 } else { 6.0 }, col.accent);
        p.circle_stroke(c, if big { 8.0 } else { 6.0 }, Stroke::new(2.0, col.bg));
        if big {
            let label = format!("{t:.0} °C → {d} %");
            let g = p.layout_no_wrap(label, egui::FontId::proportional(11.5), col.text);
            let r = egui::Rect::from_min_size(c + vec2(10.0, -28.0), g.size() + vec2(12.0, 6.0));
            p.rect_filled(r, 6.0, col.bg.gamma_multiply(0.9));
            p.galley(r.min + vec2(6.0, 3.0), g, col.text);
        }
    }
    if let Some(t) = cpu {
        let d = FanMode::Curve {
            points: points.to_vec(),
        }
        .duty_for(Some(t))
        .unwrap_or(100)
        .max(min);
        let at = to(t, d as f32);
        p.line_segment(
            [egui::pos2(at.x, plot.top()), egui::pos2(at.x, plot.bottom())],
            Stroke::new(1.0, col.text.gamma_multiply(0.35)),
        );
        p.circle_filled(at, 5.5, Color32::WHITE);
        p.circle_filled(at, 3.5, col.accent3);
    }
    released
}
