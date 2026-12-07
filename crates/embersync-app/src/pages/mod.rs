pub mod cooling;
pub mod devices;
pub mod effects;
pub mod home;
pub mod integrations;
pub mod layout;
pub mod market;
pub mod monitoring;
pub mod palette;
pub mod profiles;
pub mod settings;
pub mod welcome;

use crate::style::Colors;
use eframe::egui::{self, Color32, Sense, Stroke, Ui, vec2};
use embersync_core::ipc::FrameSnapshot;

/// Draw the live LED canvas (positions are canvas-normalised ×1000).
pub fn led_canvas(ui: &mut Ui, col: &Colors, frame: Option<&FrameSnapshot>, height: f32) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, col.radius, col.surface_alt);
    p.rect_stroke(
        rect,
        col.radius,
        Stroke::new(1.0, col.border),
        egui::StrokeKind::Inside,
    );
    let Some(f) = frame else { return resp };
    let n: usize = f.devices.iter().map(|d| d.colors.len()).sum();
    let r = if n > 400 {
        2.5
    } else if n > 150 {
        3.5
    } else {
        5.0
    };
    for d in &f.devices {
        for (pos, c) in d.positions.iter().zip(&d.colors) {
            let pt = rect.min
                + vec2(
                    pos[0] as f32 / 1000.0 * rect.width(),
                    pos[1] as f32 / 1000.0 * rect.height(),
                );
            let color = Color32::from_rgb(c.r, c.g, c.b);
            p.circle_filled(pt, r * 2.2, color.gamma_multiply(0.18));
            p.circle_filled(pt, r, color);
        }
    }
    resp
}
