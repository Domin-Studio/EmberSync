use crate::app::App;
use crate::widgets;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, vec2};
use embersync_core::device::DeviceId;
use embersync_core::ipc::Request;
use embersync_core::layout::Placement;

#[derive(Default)]
pub struct State {
    selected: Option<DeviceId>,
    /// Placement being dragged (sent to the service when the drag ends).
    dragging: Option<(DeviceId, Placement)>,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    widgets::page_title(
        ui,
        &col,
        "Layout",
        "Arrange your devices like they sit on your desk. Waves and gradients follow this layout.",
    );

    let canvas_h = (ui.available_height() - 150.0).max(260.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, canvas_h), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, col.radius, col.surface_alt);
    // Grid.
    for i in 1..10 {
        let x = rect.left() + rect.width() * i as f32 / 10.0;
        let y = rect.top() + rect.height() * i as f32 / 10.0;
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0, col.border.gamma_multiply(0.4)),
        );
        p.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0, col.border.gamma_multiply(0.4)),
        );
    }
    let to_screen = |pl: &Placement| {
        egui::Rect::from_min_size(
            rect.min + vec2(pl.x * rect.width(), pl.y * rect.height()),
            vec2(pl.w * rect.width(), pl.h * rect.height()),
        )
    };

    let mut commit: Option<(DeviceId, Placement)> = None;
    for d in st.devices.iter().filter(|d| d.enabled && d.info.led_count() > 0) {
        let mut pl = match &app.layout.dragging {
            Some((id, pl)) if *id == d.info.id => *pl,
            _ => d.placement,
        };
        let r = to_screen(&pl);
        let sel = app.layout.selected.as_ref() == Some(&d.info.id);
        let resp = ui.interact(
            r,
            ui.scope_id().with(("layout", d.info.id.as_str())),
            Sense::click_and_drag(),
        );
        if resp.clicked() || resp.drag_started() {
            app.layout.selected = Some(d.info.id.clone());
        }
        if resp.dragged() {
            let delta = resp.drag_delta();
            pl.x += delta.x / rect.width();
            pl.y += delta.y / rect.height();
            pl = pl.sanitized();
            app.layout.dragging = Some((d.info.id.clone(), pl));
        }
        if resp.drag_stopped() {
            commit = Some((d.info.id.clone(), pl));
            app.layout.dragging = None;
        }
        let r = to_screen(&pl);
        p.rect_filled(r, 6.0, col.surface.gamma_multiply(0.85));
        p.rect_stroke(
            r,
            6.0,
            Stroke::new(
                if sel { 2.0 } else { 1.0 },
                if sel { col.accent } else { col.border },
            ),
            egui::StrokeKind::Inside,
        );
        p.text(
            r.left_top() + vec2(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            &d.display_name,
            egui::FontId::proportional(12.0),
            col.muted,
        );
        resp.on_hover_cursor(egui::CursorIcon::Grab);
    }
    // Live LEDs on top (positions already in canvas space).
    if let Some(f) = &app.frame {
        let dragging = app.layout.dragging.clone();
        for df in &f.devices {
            for (pos, c) in df.positions.iter().zip(&df.colors) {
                let mut pt = rect.min
                    + vec2(
                        pos[0] as f32 / 1000.0 * rect.width(),
                        pos[1] as f32 / 1000.0 * rect.height(),
                    );
                if let Some((id, pl)) = &dragging
                    && *id == df.device
                    && let Some(orig) = st.devices.iter().find(|d| d.info.id == *id).map(|d| d.placement)
                {
                    pt += vec2((pl.x - orig.x) * rect.width(), (pl.y - orig.y) * rect.height());
                }
                p.circle_filled(pt, 3.5, Color32::from_rgb(c.r, c.g, c.b));
            }
        }
    }
    if let Some((device, placement)) = commit {
        app.send(Request::SetPlacement { device, placement });
    }

    ui.add_space(10.0);
    let Some(sel) = app.layout.selected.clone() else {
        ui.label(RichText::new("Click a device to resize or rotate it; drag to move it.").color(col.muted));
        return;
    };
    let Some(d) = st.devices.iter().find(|d| d.info.id == sel) else {
        return;
    };
    let mut pl = d.placement;
    let mut changed = false;
    widgets::card(ui, &col, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&d.display_name).strong().color(col.text));
            ui.add_space(12.0);
            changed |= ui
                .add(egui::Slider::new(&mut pl.w, 0.02..=1.0).text("Width"))
                .drag_stopped();
            changed |= ui
                .add(egui::Slider::new(&mut pl.h, 0.02..=1.0).text("Height"))
                .drag_stopped();
            if ui.button("Rotate 90°").clicked() {
                pl.rotation = (pl.rotation + 90) % 360;
                changed = true;
            }
        });
    });
    if changed {
        app.send(Request::SetPlacement {
            device: sel,
            placement: pl.sanitized(),
        });
    }
}
