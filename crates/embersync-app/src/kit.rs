//! EmberSync UI kit: the custom-drawn controls that give the app its own look.

use crate::style::Colors;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, RichText, Sense, Stroke,
    Ui, pos2, vec2,
};
use embersync_core::Rgb;

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
#[allow(dead_code)]
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Heading text in the semibold face.
pub fn h(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(semibold(size)).color(color)
}

/// Small uppercase label used above groups.
pub fn overline(ui: &mut Ui, col: &Colors, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(11.0))
            .color(col.muted)
            .extra_letter_spacing(0.8),
    );
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Horizontal multi-stop gradient filling `rect` (corners square; clip with the painter if needed).
pub fn gradient_rect(p: &egui::Painter, rect: Rect, stops: &[Color32]) {
    if stops.is_empty() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let n = stops.len().max(2);
    for i in 0..n {
        let c = stops[i.min(stops.len() - 1)];
        let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
        mesh.colored_vertex(pos2(x, rect.top()), c);
        mesh.colored_vertex(pos2(x, rect.bottom()), c);
    }
    for i in 0..(n as u32 - 1) {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Animated on/off switch.
pub fn toggle(ui: &mut Ui, col: &Colors, on: &mut bool) -> Response {
    let size = vec2(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    let track = lerp_color(col.surface_alt, col.accent, t);
    p.rect_filled(rect, CornerRadius::same(11), track);
    p.rect_stroke(
        rect,
        CornerRadius::same(11),
        Stroke::new(1.0, lerp_color(col.border, col.accent, t)),
        egui::StrokeKind::Inside,
    );
    let x = rect.left() + 11.0 + t * (rect.width() - 22.0);
    let knob = if t > 0.5 { col.bg } else { col.muted };
    p.circle_filled(
        pos2(x, rect.center().y),
        7.5 + resp.hovered() as u8 as f32 * 0.5,
        knob,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A labelled toggle row: label on the left, switch on the right.
pub fn toggle_row(ui: &mut Ui, col: &Colors, label: &str, help: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).color(col.text));
            if !help.is_empty() {
                ui.label(RichText::new(help).size(12.0).color(col.muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle(ui, col, on).changed();
        });
    });
    changed
}

/// Filled accent button with a subtle gradient — the primary call to action.
pub fn primary(ui: &mut Ui, col: &Colors, text: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(14.0), col.bg);
    let size = vec2(galley.size().x + 32.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
    let rad = col.radius.max(6) as f32;
    let r = CornerRadius::same(rad as u8);
    let end = if col.gradient {
        lerp_color(col.accent, col.accent2, 0.85)
    } else {
        col.accent
    };
    // Rounded gradient: solid rounded ends + a rectangular gradient band between them.
    p.rect_filled(rect, r, end);
    let left = Rect::from_min_size(rect.min, vec2(rad * 2.0, rect.height()));
    p.rect_filled(
        left,
        CornerRadius {
            nw: rad as u8,
            sw: rad as u8,
            ne: 0,
            se: 0,
        },
        col.accent,
    );
    let band = Rect::from_min_max(
        pos2(rect.left() + rad, rect.top()),
        pos2(rect.right() - rad, rect.bottom()),
    );
    gradient_rect(p, band, &[col.accent, end]);
    if hover > 0.0 {
        p.rect_filled(rect, r, Color32::from_white_alpha((hover * 30.0) as u8));
    }
    let text_col = if col.raw.mode == embersync_theme::Mode::Dark {
        Color32::from_rgb(8, 8, 14)
    } else {
        Color32::WHITE
    };
    p.galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, text_col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Outlined secondary button.
pub fn ghost(ui: &mut Ui, col: &Colors, text: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(13.5), col.text);
    let size = vec2(galley.size().x + 26.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
    let p = ui.painter();
    let r = CornerRadius::same(col.radius.max(6));
    p.rect_filled(rect, r, lerp_color(col.surface_alt, col.border, hover * 0.6));
    p.rect_stroke(
        rect,
        r,
        Stroke::new(1.0, lerp_color(col.border, col.accent, hover)),
        egui::StrokeKind::Inside,
    );
    p.galley(rect.center() - galley.size() / 2.0, galley, col.text);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Segmented control (tabs). Returns the newly selected index if it changed.
pub fn segmented(ui: &mut Ui, col: &Colors, items: &[&str], selected: usize) -> Option<usize> {
    let mut out = None;
    let pad = 4.0;
    let galleys: Vec<_> = items
        .iter()
        .map(|t| {
            ui.painter()
                .layout_no_wrap(t.to_string(), semibold(13.0), col.text)
        })
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 28.0).collect();
    let total = widths.iter().sum::<f32>() + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 36.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), col.surface_alt);
    p.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, col.border),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + pad;
    for (i, (g, w)) in galleys.into_iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + pad), vec2(w, rect.height() - pad * 2.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", i, items[i])), Sense::click());
        let sel = i == selected;
        if sel {
            p.rect_filled(r, CornerRadius::same(7), col.surface);
            p.rect_stroke(
                r,
                CornerRadius::same(7),
                Stroke::new(1.0, col.accent.gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(7), col.surface.gamma_multiply(0.6));
        }
        let c = if sel { col.text } else { col.muted };
        p.galley_with_override_text_color(r.center() - g.size() / 2.0, g, c);
        if resp.clicked() && !sel {
            out = Some(i);
        }
        x += w;
    }
    out
}

/// Pill chip (filters, quick choices).
pub fn chip(ui: &mut Ui, col: &Colors, text: &str, selected: bool) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(12.5), col.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 28.0), Sense::click());
    let p = ui.painter();
    let (fill, stroke, tc) = if selected {
        (col.accent.gamma_multiply(0.18), col.accent, col.text)
    } else if resp.hovered() {
        (col.surface_alt, col.border, col.text)
    } else {
        (col.surface, col.border, col.muted)
    };
    p.rect_filled(rect, CornerRadius::same(14), fill);
    p.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    p.galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, tc);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An icon on a tinted rounded square (device/category avatars).
pub fn icon_tile(ui: &mut Ui, col: &Colors, icon: &str, size: f32, tint: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same((size * 0.28) as u8),
        tint.gamma_multiply(0.14),
    );
    p.rect_stroke(
        rect,
        CornerRadius::same((size * 0.28) as u8),
        Stroke::new(1.0, tint.gamma_multiply(0.35)),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(size * 0.5),
        tint,
    );
    let _ = col;
    resp
}

/// Small coloured status dot with text.
pub fn status(ui: &mut Ui, col: &Colors, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, color);
        ui.painter()
            .circle_filled(r.center(), 7.0, color.gamma_multiply(0.18));
        ui.label(RichText::new(text).size(12.5).color(col.muted));
    });
}

/// Battery gauge.
pub fn battery(ui: &mut Ui, col: &Colors, pct: i64, charging: bool) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(34.0, 14.0), Sense::hover());
        let p = ui.painter();
        let body = Rect::from_min_size(rect.min, vec2(30.0, 14.0));
        p.rect_stroke(
            body,
            CornerRadius::same(3),
            Stroke::new(1.2, col.muted),
            egui::StrokeKind::Inside,
        );
        p.rect_filled(
            Rect::from_min_size(pos2(body.right() + 1.0, body.top() + 4.0), vec2(2.5, 6.0)),
            CornerRadius::same(1),
            col.muted,
        );
        let fill = if pct <= 15 {
            col.danger
        } else if pct <= 35 {
            col.warning
        } else {
            col.success
        };
        let w = (body.width() - 4.0) * (pct.clamp(0, 100) as f32 / 100.0);
        p.rect_filled(
            Rect::from_min_size(body.min + vec2(2.0, 2.0), vec2(w, body.height() - 4.0)),
            CornerRadius::same(2),
            fill,
        );
        ui.label(
            RichText::new(format!("{pct}%{}", if charging { " · charging" } else { "" }))
                .size(12.5)
                .color(col.text),
        );
    });
}

/// Line chart of recent values.
pub fn sparkline(ui: &mut Ui, col: &Colors, values: &[f32], size: egui::Vec2, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if values.len() < 2 {
        return;
    }
    let max = values.iter().cloned().fold(f32::MIN, f32::max).max(0.001);
    let min = values.iter().cloned().fold(f32::MAX, f32::min).min(max * 0.8);
    let range = (max - min).max(max * 0.05);
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + rect.width() * i as f32 / (values.len() - 1) as f32;
            let y = rect.bottom() - (v - min) / range * (rect.height() - 4.0) - 2.0;
            pos2(x, y)
        })
        .collect();
    let p = ui.painter();
    // Soft fill under the line.
    let mut mesh = egui::Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, color.gamma_multiply(0.22));
        mesh.colored_vertex(pos2(pt.x, rect.bottom()), color.gamma_multiply(0.0));
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
    let _ = col;
}

/// Draw a grid of LED colours as a premium "light panel": rounded cells with a soft glow.
pub fn led_panel(p: &egui::Painter, rect: Rect, cols: usize, rows: usize, colors: &[Rgb], bg: Color32) {
    p.rect_filled(rect, CornerRadius::same(10), bg);
    if cols == 0 || rows == 0 {
        return;
    }
    let cw = rect.width() / cols as f32;
    let ch = rect.height() / rows as f32;
    let gap = (cw.min(ch) * 0.16).clamp(1.0, 3.0);
    for r in 0..rows {
        for c in 0..cols {
            let Some(rgb) = colors.get(r * cols + c) else {
                continue;
            };
            let color = Color32::from_rgb(rgb.r, rgb.g, rgb.b);
            let cell = Rect::from_min_size(
                pos2(rect.left() + c as f32 * cw, rect.top() + r as f32 * ch),
                vec2(cw, ch),
            )
            .shrink(gap / 2.0);
            p.rect_filled(
                cell.expand(gap * 0.9),
                CornerRadius::same(3),
                color.gamma_multiply(0.16),
            );
            p.rect_filled(cell, CornerRadius::same(2), color);
        }
    }
}

/// Card container with optional hover highlight; returns the frame response (sensed for clicks).
pub fn card_frame(col: &Colors, selected: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(if selected { col.surface_alt } else { col.surface })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { col.accent } else { col.border },
        ))
        .corner_radius(col.radius.saturating_add(4))
        .inner_margin(16.0)
}

/// A gap-free pixel canvas (the big effect view and gallery thumbnails): the colours are uploaded as
/// a tiny texture and drawn as one rounded image with crisp (nearest) scaling.
pub fn pixel_canvas(ui: &Ui, key: &str, rect: Rect, cols: usize, rows: usize, colors: &[Rgb], radius: u8) {
    if cols == 0 || rows == 0 {
        return;
    }
    let mut bytes = Vec::with_capacity(cols * rows * 3);
    for i in 0..cols * rows {
        let c = colors.get(i).copied().unwrap_or(Rgb::BLACK);
        bytes.extend_from_slice(&[c.r, c.g, c.b]);
    }
    let image = egui::ColorImage::from_rgb([cols, rows], &bytes);
    let id = egui::Id::NULL.with(("pixel-canvas", key));
    let opts = egui::TextureOptions::NEAREST;
    let tex = match ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(id)) {
        Some(mut t) => {
            t.set(image, opts);
            t
        }
        None => {
            let t = ui.ctx().load_texture(key, image, opts);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    egui::Image::new((tex.id(), rect.size()))
        .corner_radius(radius)
        .paint_at(ui, rect);
}
