//! Layout editor: place devices on a desk-shaped canvas so spatial effects flow across them.
//!
//! Canvas: fixed 16:9, so shapes don't stretch with the window. Drag to move, corner handles to
//! resize, snapping to a grid and to other devices' edges (with guide lines), arrow keys to nudge,
//! `R` to rotate. A side panel lists every device (reach ones hidden under others) and edits the
//! selected one precisely. *Auto-arrange* builds a tidy desk layout and can be undone.

use crate::app::App;
use crate::kit;
use crate::pages::devices::kind_icon;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;
use embersync_core::device::DeviceId;
use embersync_core::ipc::{DeviceEntry, Request};
use embersync_core::layout::{Layout, Placement, default_placement};

const GRID: f32 = 0.01;
const SNAP: f32 = 0.012;
const MIN_SIZE: f32 = 0.012;
const PANEL_W: f32 = 300.0;

#[derive(Default)]
pub struct State {
    selected: Option<DeviceId>,
    drag: Option<Drag>,
    no_snap: bool,
    hide_labels: bool,
    /// Placements before the last auto-arrange, for Undo.
    undo: Option<Vec<(DeviceId, Placement)>>,
}

#[derive(Clone)]
struct Drag {
    id: DeviceId,
    handle: Handle,
    start: Placement,
    origin: Pos2,
    now: Placement,
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Move,
    /// 0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left.
    Corner(u8),
}

fn lit(st: &embersync_core::ipc::ServiceState) -> Vec<&DeviceEntry> {
    st.devices
        .iter()
        .filter(|d| d.enabled && d.info.led_count() > 0)
        .collect()
}

fn overlaps(a: &Placement, b: &Placement) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Snap `v` to the grid and to any of `targets`; returns the value and the target hit (for guides).
fn snap(v: f32, targets: &[f32], on: bool) -> (f32, Option<f32>) {
    if !on {
        return (v, None);
    }
    if let Some(t) = targets
        .iter()
        .copied()
        .filter(|t| (t - v).abs() < SNAP)
        .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
    {
        return (t, Some(t));
    }
    ((v / GRID).round() * GRID, None)
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    let devices = lit(&st);
    if let Some(sel) = &app.layout.selected
        && !devices.iter().any(|d| &d.info.id == sel)
    {
        app.layout.selected = None;
    }

    // ------------------------------------------------------------ toolbar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(
                "Place devices like they sit on your desk — waves and gradients flow across this layout.",
            )
            .color(col.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(prev) = app.layout.undo.clone()
                && kit::ghost(ui, &col, &format!("{}  Undo", icon::ARROW_COUNTER_CLOCKWISE)).clicked()
            {
                for (device, placement) in prev {
                    app.send(Request::SetPlacement { device, placement });
                }
                app.layout.undo = None;
            }
            if kit::primary(ui, &col, &format!("{}  Auto-arrange", icon::MAGIC_WAND)).clicked() {
                app.layout.undo = Some(devices.iter().map(|d| (d.info.id.clone(), d.placement)).collect());
                let order: Vec<_> = devices.iter().map(|d| (d.info.id.clone(), d.info.kind)).collect();
                for (device, placement) in Layout::arranged(&order) {
                    app.send(Request::SetPlacement { device, placement });
                }
            }
            if kit::chip(
                ui,
                &col,
                &format!("{}  Labels", icon::TAG),
                !app.layout.hide_labels,
            )
            .clicked()
            {
                app.layout.hide_labels = !app.layout.hide_labels;
            }
            if kit::chip(ui, &col, &format!("{}  Snap", icon::MAGNET), !app.layout.no_snap).clicked() {
                app.layout.no_snap = !app.layout.no_snap;
            }
        });
    });
    ui.add_space(10.0);

    ui.horizontal_top(|ui| {
        let canvas_w = (ui.available_width() - PANEL_W - 16.0).max(320.0);
        let canvas_h = (canvas_w * 9.0 / 16.0).min((ui.available_height() - 8.0).max(240.0));
        let canvas_w = canvas_w.min(canvas_h * 16.0 / 9.0);
        let (rect, bg) = ui.allocate_exact_size(vec2(canvas_w, canvas_h), Sense::click());
        canvas(app, ui, &col, rect, bg, &st, &devices);
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(
            vec2(PANEL_W, canvas_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(PANEL_W);
                panel(app, ui, &col, &devices);
            },
        );
    });

    // Keyboard: nudge / rotate the selection (not while typing in a field).
    if let Some(sel) = app.layout.selected.clone()
        && !ui.ctx().egui_wants_keyboard_input()
        && let Some(d) = devices.iter().find(|d| d.info.id == sel)
    {
        let (mut dx, mut dy, mut rot) = (0.0, 0.0, false);
        ui.input(|i| {
            let step = if i.modifiers.shift { 0.02 } else { 0.005 };
            dx += if i.key_pressed(egui::Key::ArrowLeft) {
                -step
            } else {
                0.0
            };
            dx += if i.key_pressed(egui::Key::ArrowRight) {
                step
            } else {
                0.0
            };
            dy += if i.key_pressed(egui::Key::ArrowUp) {
                -step
            } else {
                0.0
            };
            dy += if i.key_pressed(egui::Key::ArrowDown) {
                step
            } else {
                0.0
            };
            rot = i.key_pressed(egui::Key::R);
        });
        if dx != 0.0 || dy != 0.0 || rot {
            let mut p = d.placement;
            p.x += dx;
            p.y += dy;
            if rot {
                p = rotated(p, (p.rotation + 90) % 360);
            }
            app.send(Request::SetPlacement {
                device: sel,
                placement: p.sanitized(),
            });
        }
    }
}

/// Change rotation; a quarter turn swaps width and height around the centre.
fn rotated(p: Placement, rotation: u16) -> Placement {
    let quarter = (p.rotation / 90 + rotation / 90) % 2 == 1;
    let (cx, cy) = (p.x + p.w / 2.0, p.y + p.h / 2.0);
    let (w, h) = if quarter {
        (p.h * 9.0 / 16.0, p.w * 16.0 / 9.0)
    } else {
        (p.w, p.h)
    };
    let (w, h) = (w.min(1.0), h.min(1.0));
    Placement {
        x: cx - w / 2.0,
        y: cy - h / 2.0,
        w,
        h,
        rotation,
    }
    .sanitized()
}

#[allow(clippy::too_many_lines)]
fn canvas(
    app: &mut App,
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    rect: Rect,
    bg: egui::Response,
    st: &embersync_core::ipc::ServiceState,
    devices: &[&DeviceEntry],
) {
    let p = ui.painter_at(rect.expand(6.0));
    p.rect_filled(rect, 12.0, col.surface_alt);
    p.rect_stroke(rect, 12.0, Stroke::new(1.0, col.border), egui::StrokeKind::Inside);
    // A faint monitor outline, so the canvas reads as a desk.
    let mon = Rect::from_min_max(
        rect.min + vec2(rect.width() * 0.26, rect.height() * 0.10),
        rect.min + vec2(rect.width() * 0.62, rect.height() * 0.56),
    );
    p.rect_stroke(
        mon,
        8.0,
        Stroke::new(1.0, col.border.gamma_multiply(0.7)),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [
            mon.center_bottom(),
            mon.center_bottom() + vec2(0.0, rect.height() * 0.06),
        ],
        Stroke::new(1.0, col.border.gamma_multiply(0.7)),
    );
    p.text(
        mon.center(),
        egui::Align2::CENTER_CENTER,
        format!("{}  Monitor", icon::MONITOR),
        egui::FontId::proportional(12.0),
        col.border,
    );

    // Dot grid every 5 %.
    let dot = col.border.gamma_multiply(0.9);
    for i in 1..20 {
        for j in 1..20 {
            let pt = rect.min + vec2(rect.width() * i as f32 / 20.0, rect.height() * j as f32 / 20.0);
            p.circle_filled(pt, if i % 5 == 0 && j % 5 == 0 { 1.6 } else { 0.9 }, dot);
        }
    }
    let to_screen = |pl: &Placement| {
        Rect::from_min_size(
            rect.min + vec2(pl.x * rect.width(), pl.y * rect.height()),
            vec2(pl.w * rect.width(), pl.h * rect.height()),
        )
    };
    let placement_of = |app: &App, d: &DeviceEntry| match &app.layout.drag {
        Some(g) if g.id == d.info.id => g.now,
        _ => d.placement,
    };

    // Draw order: big things first, selected last (so it's on top and wins clicks).
    let mut order: Vec<&DeviceEntry> = devices.to_vec();
    order.sort_by(|a, b| {
        let sel = |d: &DeviceEntry| app.layout.selected.as_ref() == Some(&d.info.id);
        let area = |d: &DeviceEntry| d.placement.w * d.placement.h;
        sel(a).cmp(&sel(b)).then(area(b).total_cmp(&area(a)))
    });

    if bg.clicked() {
        app.layout.selected = None;
    }
    let mut commit: Option<(DeviceId, Placement)> = None;
    let mut guides: Vec<(bool, f32)> = Vec::new(); // (vertical, position)
    let snap_on = !app.layout.no_snap;

    for d in &order {
        let pl = placement_of(app, d);
        let r = to_screen(&pl);
        let sel = app.layout.selected.as_ref() == Some(&d.info.id);
        let resp = ui.interact(
            r,
            ui.scope_id().with(("layout-dev", d.info.id.as_str())),
            Sense::click_and_drag(),
        );
        if resp.clicked() || resp.drag_started() {
            app.layout.selected = Some(d.info.id.clone());
        }
        let hovered = resp.hovered();
        if resp.drag_started()
            && let Some(origin) = resp.interact_pointer_pos()
        {
            app.layout.drag = Some(Drag {
                id: d.info.id.clone(),
                handle: Handle::Move,
                start: pl,
                origin,
                now: pl,
            });
        }
        resp.on_hover_cursor(egui::CursorIcon::Grab);

        // Body.
        let fill = if sel {
            col.surface
        } else {
            col.surface.gamma_multiply(0.92)
        };
        p.rect_filled(r, 7.0, fill);
        p.rect_stroke(
            r,
            7.0,
            Stroke::new(
                if sel { 2.0 } else { 1.0 },
                if sel { col.accent } else { col.border },
            ),
            egui::StrokeKind::Inside,
        );
        {
            let label = format!("{}  {}", kind_icon(d.info.kind), d.display_name);
            let font = egui::FontId::proportional(11.5);
            let galley = p.layout_no_wrap(label, font, if sel { col.text } else { col.muted });
            let fits = galley.size().x + 12.0 < r.width() && r.height() > 26.0;
            // Small boxes (RAM sticks, mice) only show their name when hovered or selected.
            let show = sel || hovered || (fits && !app.layout.hide_labels);
            if show {
                let at = if fits {
                    r.left_top() + vec2(7.0, 5.0)
                } else {
                    r.left_top() - vec2(0.0, galley.size().y + 3.0)
                };
                if !fits {
                    let bgr = Rect::from_min_size(at - vec2(4.0, 2.0), galley.size() + vec2(8.0, 4.0));
                    p.rect_filled(bgr, 4.0, col.surface.gamma_multiply(0.95));
                }
                p.galley(at, galley, col.text);
            }
        }
    }

    // Resize handles on the selection (registered last so they win over the body).
    if let Some(sel) = app.layout.selected.clone()
        && let Some(d) = devices.iter().find(|d| d.info.id == sel)
    {
        let pl = placement_of(app, d);
        let r = to_screen(&pl);
        for (i, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
            .into_iter()
            .enumerate()
        {
            let hr = Rect::from_center_size(c, vec2(12.0, 12.0));
            let resp = ui.interact(hr, ui.scope_id().with(("layout-handle", i)), Sense::drag());
            if resp.drag_started()
                && let Some(origin) = resp.interact_pointer_pos()
            {
                app.layout.drag = Some(Drag {
                    id: sel.clone(),
                    handle: Handle::Corner(i as u8),
                    start: pl,
                    origin,
                    now: pl,
                });
            }
            let cursor = if i % 2 == 0 {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            };
            resp.on_hover_cursor(cursor);
            p.rect_filled(Rect::from_center_size(c, vec2(9.0, 9.0)), 2.0, col.accent);
            p.rect_stroke(
                Rect::from_center_size(c, vec2(9.0, 9.0)),
                2.0,
                Stroke::new(1.5, col.bg),
                egui::StrokeKind::Outside,
            );
        }
    }

    // Apply an active drag.
    if let Some(mut g) = app.layout.drag.clone() {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.any_released() || !i.pointer.any_down());
        if let Some(pos) = pointer {
            let dx = (pos.x - g.origin.x) / rect.width();
            let dy = (pos.y - g.origin.y) / rect.height();
            let others: Vec<Placement> = devices
                .iter()
                .filter(|d| d.info.id != g.id)
                .map(|d| d.placement)
                .collect();
            let xs: Vec<f32> = [0.0, 0.5, 1.0]
                .into_iter()
                .chain(others.iter().flat_map(|o| [o.x, o.x + o.w, o.x + o.w / 2.0]))
                .collect();
            let ys: Vec<f32> = [0.0, 0.5, 1.0]
                .into_iter()
                .chain(others.iter().flat_map(|o| [o.y, o.y + o.h, o.y + o.h / 2.0]))
                .collect();
            let s = g.start;
            let mut n = s;
            match g.handle {
                Handle::Move => {
                    // Snap whichever edge (or the centre) is closest to a target.
                    let best = |base: f32, size: f32, targets: &[f32]| {
                        [0.0, size / 2.0, size]
                            .into_iter()
                            .map(|off| {
                                let (v, hit) = snap(base + off, targets, snap_on);
                                (v - off, hit, (v - (base + off)).abs())
                            })
                            .min_by(|a, b| (a.1.is_none(), a.2).partial_cmp(&(b.1.is_none(), b.2)).unwrap())
                            .unwrap()
                    };
                    let (x, hx, _) = best(s.x + dx, s.w, &xs);
                    let (y, hy, _) = best(s.y + dy, s.h, &ys);
                    n.x = x;
                    n.y = y;
                    guides.extend(hx.map(|v| (true, v)));
                    guides.extend(hy.map(|v| (false, v)));
                }
                Handle::Corner(c) => {
                    let (left, top) = (c == 0 || c == 3, c == 0 || c == 1);
                    let (x0, x1) = (s.x, s.x + s.w);
                    let (y0, y1) = (s.y, s.y + s.h);
                    let (ex, hx) = snap(if left { x0 + dx } else { x1 + dx }, &xs, snap_on);
                    let (ey, hy) = snap(if top { y0 + dy } else { y1 + dy }, &ys, snap_on);
                    let (nx0, nx1) = if left {
                        (ex.min(x1 - MIN_SIZE), x1)
                    } else {
                        (x0, ex.max(x0 + MIN_SIZE))
                    };
                    let (ny0, ny1) = if top {
                        (ey.min(y1 - MIN_SIZE), y1)
                    } else {
                        (y0, ey.max(y0 + MIN_SIZE))
                    };
                    n = Placement {
                        x: nx0,
                        y: ny0,
                        w: nx1 - nx0,
                        h: ny1 - ny0,
                        rotation: s.rotation,
                    };
                    guides.extend(hx.map(|v| (true, v)));
                    guides.extend(hy.map(|v| (false, v)));
                }
            }
            g.now = n.sanitized();
        }
        if released {
            if g.now != g.start {
                commit = Some((g.id.clone(), g.now));
            }
            app.layout.drag = None;
        } else {
            app.layout.drag = Some(g);
            ui.ctx().request_repaint();
        }
    }

    // Snap guides.
    for (vertical, v) in guides {
        let stroke = Stroke::new(1.0, col.accent.gamma_multiply(0.8));
        if vertical {
            let x = rect.left() + v * rect.width();
            p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], stroke);
        } else {
            let y = rect.top() + v * rect.height();
            p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], stroke);
        }
    }

    // Live LEDs (positions are canvas-space; while dragging, map them into the new box).
    if let Some(f) = &app.frame {
        let drag = app.layout.drag.clone();
        for df in &f.devices {
            let moving = drag.as_ref().filter(|g| g.id == df.device);
            for (pos, c) in df.positions.iter().zip(&df.colors) {
                let (mut u, mut v) = (pos[0] as f32 / 1000.0, pos[1] as f32 / 1000.0);
                if let Some(g) = moving {
                    let (lu, lv) = (
                        (u - g.start.x) / g.start.w.max(1e-4),
                        (v - g.start.y) / g.start.h.max(1e-4),
                    );
                    u = g.now.x + lu * g.now.w;
                    v = g.now.y + lv * g.now.h;
                }
                let pt = rect.min + vec2(u * rect.width(), v * rect.height());
                let c = Color32::from_rgb(c.r, c.g, c.b);
                p.circle_filled(pt, 5.0, c.gamma_multiply(0.18));
                p.circle_filled(pt, 2.8, c);
            }
        }
    }
    let _ = st;

    if let Some((device, placement)) = commit {
        app.send(Request::SetPlacement { device, placement });
    }
}

fn panel(app: &mut App, ui: &mut egui::Ui, col: &crate::style::Colors, devices: &[&DeviceEntry]) {
    // ---------------------------------------------------- device list
    kit::card_frame(col, false).inner_margin(14.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        kit::overline(ui, col, &format!("Devices · {}", devices.len()));
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("layout-list")
            .max_height((devices.len() as f32 * 40.0).min(360.0))
            .show(ui, |ui| {
                for d in devices {
                    let sel = app.layout.selected.as_ref() == Some(&d.info.id);
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    if sel || resp.hovered() {
                        ui.painter().rect_filled(
                            r,
                            6.0,
                            if sel {
                                col.accent.gamma_multiply(0.18)
                            } else {
                                col.surface_alt
                            },
                        );
                    }
                    ui.painter().text(
                        r.left_center() + vec2(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        kind_icon(d.info.kind),
                        egui::FontId::proportional(16.0),
                        if sel { col.accent } else { col.muted },
                    );
                    ui.painter().text(
                        r.left_center() + vec2(34.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        &d.display_name,
                        kit::semibold(12.5),
                        col.text,
                    );
                    ui.painter().text(
                        r.right_center() - vec2(8.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        format!("{}", d.info.led_count()),
                        egui::FontId::proportional(11.0),
                        col.muted,
                    );
                    if resp.clicked() {
                        app.layout.selected = Some(d.info.id.clone());
                    }
                }
            });
    });
    ui.add_space(10.0);

    // ---------------------------------------------------- inspector
    let Some(d) = app
        .layout
        .selected
        .clone()
        .and_then(|s| devices.iter().find(|d| d.info.id == s).copied())
    else {
        kit::card_frame(col, false).inner_margin(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Select a device to position it precisely.").color(col.muted));
            ui.add_space(6.0);
            for tip in [
                "Drag to move, drag a corner to resize",
                "Arrow keys nudge (Shift = more)",
                "R rotates by 90°",
            ] {
                ui.label(RichText::new(format!("•  {tip}")).size(12.0).color(col.muted));
            }
        });
        return;
    };
    let mut pl = d.placement;
    let mut changed = false;
    kit::card_frame(col, true).inner_margin(14.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(kind_icon(d.info.kind)).size(18.0).color(col.accent));
            ui.label(
                RichText::new(&d.display_name)
                    .font(kit::semibold(14.0))
                    .color(col.text),
            );
        });
        ui.label(
            RichText::new(match d.info.led_count() {
                1 => "1 LED".to_string(),
                n => format!("{n} LEDs"),
            })
            .size(11.5)
            .color(col.muted),
        );
        ui.add_space(8.0);
        let pct = |ui: &mut egui::Ui, label: &str, v: &mut f32| {
            ui.label(RichText::new(label).size(12.0).color(col.muted));
            let mut x = *v * 100.0;
            let r = ui.add(
                egui::DragValue::new(&mut x)
                    .range(0.0..=100.0)
                    .speed(0.2)
                    .suffix(" %")
                    .max_decimals(1),
            );
            if r.changed() {
                *v = x / 100.0;
            }
            r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())
        };
        egui::Grid::new("layout-inspector")
            .num_columns(4)
            .spacing(vec2(8.0, 6.0))
            .show(ui, |ui| {
                changed |= pct(ui, "X", &mut pl.x);
                changed |= pct(ui, "Y", &mut pl.y);
                ui.end_row();
                changed |= pct(ui, "Width", &mut pl.w);
                changed |= pct(ui, "Height", &mut pl.h);
                ui.end_row();
            });
        ui.add_space(8.0);
        ui.label(RichText::new("Rotation").size(12.0).color(col.muted));
        if let Some(i) = kit::segmented(
            ui,
            col,
            &["0°", "90°", "180°", "270°"],
            (pl.rotation / 90) as usize,
        ) {
            pl = rotated(pl, i as u16 * 90);
            changed = true;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if kit::ghost(ui, col, &format!("{}  Default spot", icon::ARROW_U_UP_LEFT)).clicked() {
                pl = default_placement(d.info.kind, 0);
                changed = true;
            }
            if kit::ghost(ui, col, &format!("{}  Centre", icon::ALIGN_CENTER_HORIZONTAL)).clicked() {
                pl.x = (1.0 - pl.w) / 2.0;
                changed = true;
            }
        });
        let hits: Vec<&str> = devices
            .iter()
            .filter(|o| o.info.id != d.info.id && overlaps(&o.placement, &d.placement))
            .map(|o| o.display_name.as_str())
            .collect();
        if !hits.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "{}  Overlaps {} — overlapping areas show the same colours.",
                    icon::INFO,
                    hits.join(", ")
                ))
                .size(11.5)
                .color(col.muted),
            );
        }
    });
    if changed {
        app.send(Request::SetPlacement {
            device: d.info.id.clone(),
            placement: pl.sanitized(),
        });
    }
}
