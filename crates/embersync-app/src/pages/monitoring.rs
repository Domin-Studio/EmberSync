//! Monitoring: live gauges and 2-minute charts for CPU temperature and load, memory, fans and
//! EmberSync itself. Sampled once per second, only while the window is open.

use crate::app::App;
use crate::kit;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

const HISTORY: usize = 120;

#[derive(Default)]
pub struct State {
    last: Option<Instant>,
    prev_cpu: Option<(u64, u64)>,
    pub cpu_load: VecDeque<f32>,
    pub cpu_temp: VecDeque<f32>,
    pub memory: VecDeque<f32>,
    pub service_mb: VecDeque<f32>,
    pub fans: BTreeMap<String, VecDeque<f32>>,
    mem_total_gb: f32,
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

/// Take one sample per second (called every frame from the app, cheap otherwise).
pub fn sample(app: &mut App) {
    let m = &mut app.monitoring;
    if m.last.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return;
    }
    m.last = Some(Instant::now());
    if let Some((idle, total)) = crate::platform::cpu_times() {
        if let Some((pi, pt)) = m.prev_cpu {
            let dt = total.saturating_sub(pt);
            if dt > 0 {
                push(
                    &mut m.cpu_load,
                    100.0 * (1.0 - idle.saturating_sub(pi) as f32 / dt as f32),
                );
            }
        }
        m.prev_cpu = Some((idle, total));
    }
    if let Some((load, total, _)) = crate::platform::memory() {
        push(&mut m.memory, load as f32);
        m.mem_total_gb = total as f32 / 1_073_741_824.0;
    }
    if let Some(st) = &app.state {
        push(&mut m.service_mb, st.stats.private_bytes as f32 / 1_048_576.0);
        if let Some(hw) = &st.hw_sensors {
            if let Some(t) = hw
                .temps
                .iter()
                .find(|t| t.name == "CPU" || t.name == "CPU socket")
            {
                push(&mut m.cpu_temp, t.celsius);
            }
            for f in hw.fans.iter().filter(|f| f.rpm.is_some_and(|r| r > 0)) {
                push(
                    m.fans.entry(f.name.clone()).or_default(),
                    f.rpm.unwrap_or(0) as f32,
                );
            }
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    let m = &app.monitoring;
    ui.label(
        RichText::new("Live readings from this PC, sampled once per second while this window is open. Nothing is recorded or sent anywhere.")
            .color(col.muted),
    );
    ui.add_space(12.0);
    let w = ui.available_width();
    let gap = 14.0;
    let last = |q: &VecDeque<f32>| q.back().copied();

    egui::ScrollArea::vertical().id_salt("monitoring").show(ui, |ui| {
        // ------------------------------------------------ gauges
        let gw = (w - gap * 3.0) / 4.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            gauge_card(
                ui,
                &col,
                gw,
                "CPU temperature",
                "Motherboard sensor",
                last(&m.cpu_temp),
                20.0,
                100.0,
                "°C",
                true,
            );
            gauge_card(
                ui,
                &col,
                gw,
                "CPU load",
                "All cores",
                last(&m.cpu_load),
                0.0,
                100.0,
                "%",
                false,
            );
            gauge_card(
                ui,
                &col,
                gw,
                "Memory in use",
                &format!("{:.0} GB installed", m.mem_total_gb),
                last(&m.memory),
                0.0,
                100.0,
                "%",
                false,
            );
            let fan = st
                .hw_sensors
                .as_ref()
                .and_then(|s| s.fans.iter().find(|f| f.name == "CPUFAN").and_then(|f| f.duty));
            gauge_card(
                ui,
                &col,
                gw,
                "CPU fan",
                "Duty",
                fan.map(|d| d as f32),
                0.0,
                100.0,
                "%",
                false,
            );
        });
        ui.add_space(gap);

        // ------------------------------------------------ charts
        let cw = (w - gap) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            chart_card(
                ui,
                &col,
                cw,
                "CPU temperature",
                &[("CPU", &m.cpu_temp, col.danger)],
                "°C",
                None,
            );
            chart_card(
                ui,
                &col,
                cw,
                "CPU load",
                &[("Load", &m.cpu_load, col.accent)],
                "%",
                Some(100.0),
            );
        });
        ui.add_space(gap);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let palette = [col.accent, col.accent3, col.warning, col.accent2, col.success];
            let series: Vec<(&str, &VecDeque<f32>, Color32)> = m
                .fans
                .iter()
                .enumerate()
                .map(|(i, (n, q))| (n.as_str(), q, palette[i % palette.len()]))
                .collect();
            chart_card(ui, &col, cw, "Fan speeds", &series, "rpm", None);
            chart_card(
                ui,
                &col,
                cw,
                "EmberSync service memory",
                &[("Private", &m.service_mb, col.accent2)],
                "MB",
                None,
            );
        });
        if st.hw_sensors.is_none() {
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "{}  Temperatures and fans need EmberSync's hardware helper (set up from Integrations).",
                    icon::INFO
                ))
                .size(12.0)
                .color(col.muted),
            );
        }
    });
}

/// Arc points from angle `a0` to `a1` (radians, 0 = right, clockwise in screen space).
fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 48;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn gauge_card(
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    w: f32,
    title: &str,
    sub: &str,
    value: Option<f32>,
    min: f32,
    max: f32,
    unit: &str,
    warm: bool,
) {
    ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        kit::card_frame(col, false).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(w - 32.0);
            ui.label(RichText::new(title).font(kit::semibold(14.0)).color(col.text));
            ui.label(RichText::new(sub).size(11.5).color(col.muted));
            let size = (w - 32.0).min(170.0);
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(size, size * 0.86), Sense::hover());
                let p = ui.painter();
                let c = rect.center() + vec2(0.0, size * 0.06);
                let r = size * 0.38;
                let (a0, a1) = (std::f32::consts::PI * 0.75, std::f32::consts::PI * 2.25);
                p.add(egui::Shape::line(
                    arc(c, r, a0, a1),
                    Stroke::new(12.0, col.surface_alt),
                ));
                match value {
                    Some(v) => {
                        let t = ((v - min) / (max - min)).clamp(0.0, 1.0);
                        let color = if warm && v >= 80.0 {
                            col.danger
                        } else if warm && v >= 65.0 {
                            col.warning
                        } else {
                            col.accent
                        };
                        if t > 0.005 {
                            p.add(egui::Shape::line(
                                arc(c, r, a0, a0 + (a1 - a0) * t),
                                Stroke::new(12.0, color),
                            ));
                        }
                        p.text(
                            c - vec2(0.0, 6.0),
                            egui::Align2::CENTER_CENTER,
                            format!("{v:.0}"),
                            kit::bold(34.0),
                            col.text,
                        );
                        p.text(
                            c + vec2(0.0, 22.0),
                            egui::Align2::CENTER_CENTER,
                            unit,
                            egui::FontId::proportional(13.0),
                            col.muted,
                        );
                    }
                    None => {
                        p.text(c, egui::Align2::CENTER_CENTER, "—", kit::bold(30.0), col.muted);
                    }
                }
            });
        });
    });
}

fn chart_card(
    ui: &mut egui::Ui,
    col: &crate::style::Colors,
    w: f32,
    title: &str,
    series: &[(&str, &VecDeque<f32>, Color32)],
    unit: &str,
    fixed_max: Option<f32>,
) {
    ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        kit::card_frame(col, false).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(w - 32.0);
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(title).font(kit::semibold(14.0)).color(col.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (name, q, c) in series.iter().rev() {
                        if let Some(v) = q.back() {
                            ui.label(
                                RichText::new(format!("{v:.0} {unit}"))
                                    .font(kit::semibold(13.0))
                                    .color(col.text),
                            );
                            if series.len() > 1 {
                                ui.label(RichText::new(*name).size(11.5).color(*c));
                            }
                        }
                    }
                });
            });
            let (rect, _) = ui.allocate_exact_size(vec2(w - 32.0, 150.0), Sense::hover());
            let p = ui.painter();
            let plot = Rect::from_min_max(rect.min + vec2(36.0, 6.0), rect.max - vec2(4.0, 18.0));
            let all = series.iter().flat_map(|(_, q, _)| q.iter().copied());
            let (lo, hi) = all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let (lo, hi) = match fixed_max {
                Some(m) => (0.0, m),
                None if lo <= hi => {
                    let pad = ((hi - lo) * 0.2).max(2.0);
                    ((lo - pad).max(0.0), hi + pad)
                }
                None => (0.0, 1.0),
            };
            for i in 0..=2 {
                let v = lo + (hi - lo) * i as f32 / 2.0;
                let y = plot.bottom() - plot.height() * i as f32 / 2.0;
                p.line_segment(
                    [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                    Stroke::new(1.0, col.border.gamma_multiply(0.5)),
                );
                p.text(
                    egui::pos2(rect.left(), y),
                    egui::Align2::LEFT_CENTER,
                    format!("{v:.0}"),
                    egui::FontId::proportional(10.5),
                    col.muted,
                );
            }
            for (x, label) in [
                (plot.left(), "−2 min"),
                (plot.center().x, "−1 min"),
                (plot.right(), "now"),
            ] {
                p.text(
                    egui::pos2(x, rect.bottom() - 6.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(10.5),
                    col.muted,
                );
            }
            if series.iter().all(|(_, q, _)| q.len() < 2) {
                p.text(
                    plot.center(),
                    egui::Align2::CENTER_CENTER,
                    "Collecting…",
                    egui::FontId::proportional(12.0),
                    col.muted,
                );
                return;
            }
            for (_, q, c) in series {
                let n = q.len();
                if n < 2 {
                    continue;
                }
                let pts: Vec<Pos2> = q
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let x = plot.right() - plot.width() * (n - 1 - i) as f32 / (HISTORY - 1) as f32;
                        let y = plot.bottom() - plot.height() * ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
                        egui::pos2(x, y)
                    })
                    .collect();
                if series.len() == 1 {
                    // Soft area under a single line.
                    let mut mesh = egui::Mesh::default();
                    for w in pts.windows(2) {
                        let base = mesh.vertices.len() as u32;
                        let top = c.gamma_multiply(0.25);
                        let bot = c.gamma_multiply(0.0);
                        mesh.colored_vertex(w[0], top);
                        mesh.colored_vertex(w[1], top);
                        mesh.colored_vertex(egui::pos2(w[1].x, plot.bottom()), bot);
                        mesh.colored_vertex(egui::pos2(w[0].x, plot.bottom()), bot);
                        mesh.add_triangle(base, base + 1, base + 2);
                        mesh.add_triangle(base, base + 2, base + 3);
                    }
                    p.add(egui::Shape::mesh(mesh));
                }
                p.add(egui::Shape::line(pts, Stroke::new(2.0, *c)));
            }
        });
    });
}
