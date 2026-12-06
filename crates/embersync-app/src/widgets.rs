//! Reusable widgets: cards, badges, nav items, setting editors, effect-parameter editors.

use crate::style::{Colors, c};
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, vec2};
use egui_phosphor::regular as icon;
use embersync_core::Rgb;
use embersync_core::device::SupportLevel;
use embersync_core::effect::{ParamDescriptor, ParamKind, ParamValue};
use embersync_core::settings::{DpiStages, SettingDescriptor, SettingKind, SettingValue};

pub fn rgb32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

pub fn logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    let center = rect.center();
    let n = 36;
    for i in 0..n {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
        let col = embersync_core::color::sample_palette(
            &[
                Rgb::EMBER_CYAN,
                Rgb::EMBER_PURPLE,
                Rgb::EMBER_MAGENTA,
                Rgb::EMBER_CYAN,
            ],
            i as f32 / n as f32,
            false,
        );
        let r = size * 0.42;
        p.line_segment(
            [
                center + vec2(a0.cos(), a0.sin()) * r,
                center + vec2(a1.cos(), a1.sin()) * r,
            ],
            Stroke::new(size * 0.12, rgb32(col)),
        );
    }
    p.circle_filled(center, size * 0.14, Color32::from_rgb(0xFF, 0x8A, 0x3D));
}

#[allow(dead_code)]
pub fn nav_item(ui: &mut Ui, col: &Colors, ic: &str, label: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let p = ui.painter();
    let inner = rect.shrink2(vec2(10.0, 2.0));
    if selected {
        p.rect_filled(inner, col.radius, col.surface_alt);
        let bar = egui::Rect::from_min_size(inner.min, vec2(3.0, inner.height()));
        if col.gradient {
            paint_vertical_gradient_rect(p, bar, col.accent, col.accent3);
        } else {
            p.rect_filled(bar, 1.0, col.accent);
        }
    } else if resp.hovered() {
        p.rect_filled(inner, col.radius, col.surface);
    }
    let text_col = if selected { col.text } else { col.muted };
    p.text(
        inner.left_center() + vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        ic,
        egui::FontId::proportional(18.0),
        if selected { col.accent } else { text_col },
    );
    p.text(
        inner.left_center() + vec2(42.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.5),
        text_col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn paint_vertical_gradient_rect(p: &egui::Painter, rect: egui::Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(egui::Shape::mesh(mesh));
}

pub fn paint_vertical_gradient(ui: &Ui, rect: egui::Rect, top: Color32, bottom: Color32) {
    paint_vertical_gradient_rect(ui.painter(), rect, top, bottom);
}

#[allow(dead_code)]
pub fn accent_strip(ui: &mut Ui, col: &Colors, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
    let mut mesh = egui::Mesh::default();
    let stops = [col.accent, col.accent2, col.accent3];
    for (i, s) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / 2.0;
        mesh.colored_vertex(egui::pos2(x, rect.top()), *s);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), *s);
    }
    for i in 0..2u32 {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Page intro line under the top bar (the page name itself is shown in the top bar).
pub fn page_title(ui: &mut Ui, col: &Colors, _title: &str, subtitle: &str) {
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).color(col.muted));
        ui.add_space(14.0);
    }
}

pub fn card<R>(ui: &mut Ui, col: &Colors, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(col.surface)
        .stroke(Stroke::new(1.0, col.border))
        .corner_radius(col.radius.saturating_add(4))
        .inner_margin(18.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn section(ui: &mut Ui, col: &Colors, text: &str) {
    ui.add_space(6.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.5)
            .strong()
            .color(col.muted),
    );
    ui.add_space(2.0);
}

pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color));
        })
        .response
}

pub fn support_badge(ui: &mut Ui, col: &Colors, s: SupportLevel) {
    let color = match s {
        SupportLevel::Verified => col.success,
        SupportLevel::Experimental => col.warning,
        SupportLevel::Simulated => col.muted,
        SupportLevel::Community => col.accent2,
    };
    let _ = badge(ui, s.label(), color).on_hover_text(match s {
        SupportLevel::Verified => "Tested by the EmberSync team on this exact hardware.",
        SupportLevel::Experimental => {
            "Implemented from protocol research, not yet tested on physical hardware."
        }
        SupportLevel::Simulated => "A virtual device for trying EmberSync without hardware.",
        SupportLevel::Community => "Provided by a community plugin.",
    });
}

#[allow(dead_code)]
pub fn stat(ui: &mut Ui, col: &Colors, label: &str, value: String) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(11.5).color(col.muted));
        ui.label(RichText::new(value).size(20.0).strong().color(col.text));
    });
}

pub fn color_button(ui: &mut Ui, color: &mut Rgb) -> bool {
    let mut arr = [color.r, color.g, color.b];
    let changed = ui.color_edit_button_srgb(&mut arr).changed();
    if changed {
        *color = Rgb::new(arr[0], arr[1], arr[2]);
    }
    changed
}

/// Inline colour editor: swatch (opens the full picker), hex field, and hue / saturation /
/// brightness sliders drawn as gradients. Returns true if the colour changed.
pub fn color_editor(ui: &mut Ui, col: &Colors, key: &str, c: &mut Rgb) -> bool {
    use egui::ecolor::Hsva;
    let mut changed = false;
    let hsva0 = Hsva::from_srgb([c.r, c.g, c.b]);
    // Keep hue/saturation while the colour is grey or black (HSV loses them).
    let id = ui.make_persistent_id(("color-hs", key));
    let (mut h, mut s, mut v) = (hsva0.h, hsva0.s, hsva0.v);
    if let Some((ph, ps)) = ui.data(|d| d.get_temp::<(f32, f32)>(id))
        && (s < 0.01 || v < 0.01)
    {
        h = ph;
        if v < 0.01 {
            s = ps;
        }
    }
    ui.horizontal(|ui| {
        changed |= color_button(ui, c);
        let mut hex = format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b);
        let r = ui.add(
            egui::TextEdit::singleline(&mut hex)
                .desired_width(84.0)
                .font(egui::TextStyle::Monospace),
        );
        if r.changed()
            && let Some(rgb) = parse_hex(&hex)
        {
            *c = rgb;
            changed = true;
        }
    });
    if changed {
        let n = Hsva::from_srgb([c.r, c.g, c.b]);
        (h, s, v) = (n.h, n.s, n.v);
    }
    let w = ui.available_width().max(120.0);
    let mut edited = false;
    edited |= gradient_slider(ui, col, "Hue", w, &mut h, |t| Hsva::new(t, 1.0, 1.0, 1.0).into());
    edited |= gradient_slider(ui, col, "Saturation", w, &mut s, |t| {
        Hsva::new(h, t, v.max(0.35), 1.0).into()
    });
    edited |= gradient_slider(ui, col, "Brightness", w, &mut v, |t| {
        Hsva::new(h, s, t, 1.0).into()
    });
    if edited {
        let [r, g, b] = Hsva::new(h, s, v, 1.0).to_srgb();
        *c = Rgb::new(r, g, b);
        changed = true;
    }
    ui.data_mut(|d| d.insert_temp(id, (h, s)));
    changed
}

fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// A labelled 0..=1 slider whose track is a colour gradient (`at(t)` gives the colour at t).
fn gradient_slider(
    ui: &mut Ui,
    col: &Colors,
    label: &str,
    w: f32,
    value: &mut f32,
    at: impl Fn(f32) -> Color32,
) -> bool {
    ui.label(RichText::new(label).size(11.5).color(col.muted));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 14.0), Sense::click_and_drag());
    let track = rect.shrink2(vec2(7.0, 3.0));
    let p = ui.painter();
    let mut mesh = egui::Mesh::default();
    let steps = 24;
    for i in 0..steps {
        let (t0, t1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
        let x0 = track.left() + t0 * track.width();
        let x1 = track.left() + t1 * track.width();
        let base = mesh.vertices.len() as u32;
        for (x, y, c) in [
            (x0, track.top(), at(t0)),
            (x1, track.top(), at(t1)),
            (x1, track.bottom(), at(t1)),
            (x0, track.bottom(), at(t0)),
        ] {
            mesh.colored_vertex(egui::pos2(x, y), c);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    p.add(egui::Shape::mesh(mesh));
    p.rect_stroke(
        track,
        4.0,
        Stroke::new(1.0, col.border),
        egui::StrokeKind::Outside,
    );
    let mut changed = false;
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *value = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        changed = true;
    }
    let knob = egui::pos2(
        track.left() + value.clamp(0.0, 1.0) * track.width(),
        track.center().y,
    );
    p.circle_filled(knob, 7.0, at(*value));
    p.circle_stroke(knob, 7.0, Stroke::new(2.0, Color32::WHITE));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.add_space(2.0);
    changed
}

/// Editor for one effect parameter. Returns true if the value changed.
pub fn param_editor(ui: &mut Ui, col: &Colors, d: &ParamDescriptor, v: &mut ParamValue) -> bool {
    let mut changed = false;
    ui.label(RichText::new(&d.label).size(13.0).color(col.muted));
    if let (ParamKind::Color, ParamValue::Color(c)) = (&d.kind, &mut *v) {
        return color_editor(ui, col, &d.key, c);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(120.0);
        match (&d.kind, &mut *v) {
            (ParamKind::Float { min, max, .. }, ParamValue::Float(f)) => {
                changed = ui
                    .add(egui::Slider::new(f, *min..=*max).max_decimals(2))
                    .changed();
            }
            (ParamKind::Bool, ParamValue::Bool(b)) => changed = ui.checkbox(b, "").changed(),
            (ParamKind::Color, ParamValue::Color(c)) => changed = color_button(ui, c),
            (ParamKind::Choice { options }, ParamValue::Choice(cur)) => {
                let label = options
                    .iter()
                    .find(|(k, _)| k == cur)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| cur.clone());
                egui::ComboBox::from_id_salt(&d.key)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (k, l) in options {
                            if ui.selectable_label(cur == k, l).clicked() {
                                *cur = k.clone();
                                changed = true;
                            }
                        }
                    });
            }
            (ParamKind::Palette { max_colors }, ParamValue::Palette(p)) => {
                let mut remove = None;
                for (i, c) in p.iter_mut().enumerate() {
                    if color_button(ui, c) {
                        changed = true;
                    }
                    if i > 0
                        && ui
                            .add(
                                egui::Button::new(RichText::new(icon::X).size(12.0).color(col.muted))
                                    .frame(false),
                            )
                            .on_hover_text("Remove colour")
                            .clicked()
                    {
                        remove = Some(i);
                    }
                }
                if let Some(i) = remove {
                    p.remove(i);
                    changed = true;
                }
                if p.len() < *max_colors as usize
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Add", icon::PLUS))
                                    .size(12.5)
                                    .color(col.text),
                            )
                            .fill(col.surface_alt)
                            .stroke(egui::Stroke::new(1.0, col.border)),
                        )
                        .on_hover_text("Add colour")
                        .clicked()
                {
                    p.push(*p.last().unwrap_or(&Rgb::WHITE));
                    changed = true;
                }
            }
            _ => {
                ui.label(RichText::new("(invalid value — using default)").color(col.warning));
                *v = d.default.clone();
                changed = true;
            }
        }
    });
    changed
}

/// Editor for one device setting. Returns a value to apply when the user commits a change.
pub fn setting_editor(
    ui: &mut Ui,
    col: &Colors,
    d: &SettingDescriptor,
    current: Option<&SettingValue>,
    scratch: &mut Option<SettingValue>,
) -> Option<SettingValue> {
    let mut apply = None;
    ui.horizontal(|ui| {
        ui.add_sized(
            [170.0, 22.0],
            egui::Label::new(RichText::new(&d.label).color(col.text)),
        )
        .on_hover_text(if d.help.is_empty() { &d.label } else { &d.help });
        match &d.kind {
            SettingKind::Status => {
                let text = match current {
                    Some(SettingValue::Int(i)) if d.key.contains("battery") => format!("{i}%"),
                    Some(SettingValue::Int(i)) => i.to_string(),
                    Some(SettingValue::Bool(b)) => if *b { "Yes" } else { "No" }.to_string(),
                    Some(SettingValue::Text(t)) => t.clone(),
                    Some(other) => format!("{other:?}"),
                    None => "Unknown".into(),
                };
                ui.label(RichText::new(text).strong().color(col.text));
            }
            SettingKind::Toggle => {
                let mut b = matches!(current, Some(SettingValue::Bool(true)));
                if ui.checkbox(&mut b, "").changed() {
                    apply = Some(SettingValue::Bool(b));
                }
            }
            SettingKind::Range { min, max, step, unit } => {
                let cur = match (scratch.as_ref(), current) {
                    (Some(SettingValue::Int(i)), _) | (None, Some(SettingValue::Int(i))) => *i,
                    _ => *min,
                };
                let mut v = cur;
                let r = ui.add(
                    egui::Slider::new(&mut v, *min..=*max)
                        .step_by(*step as f64)
                        .suffix(format!(" {unit}")),
                );
                if r.changed() {
                    *scratch = Some(SettingValue::Int(v));
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    apply = Some(SettingValue::Int(v));
                    *scratch = None;
                }
                if current.is_none() && scratch.is_none() {
                    ui.label(RichText::new("not set").size(11.5).color(col.muted));
                }
            }
            SettingKind::Choice { options } => {
                let cur = match current {
                    Some(SettingValue::Int(i)) => {
                        options.iter().find(|o| o.value == *i).map(|o| o.label.clone())
                    }
                    _ => None,
                };
                egui::ComboBox::from_id_salt(&d.key)
                    .selected_text(cur.unwrap_or_else(|| "Not set".into()))
                    .show_ui(ui, |ui| {
                        for o in options {
                            if ui
                                .selectable_label(
                                    matches!(current, Some(SettingValue::Int(i)) if *i == o.value),
                                    &o.label,
                                )
                                .clicked()
                            {
                                apply = Some(SettingValue::Int(o.value));
                            }
                        }
                    });
            }
            SettingKind::Color => {
                let mut cval = match current {
                    Some(SettingValue::Color(c)) => *c,
                    _ => Rgb::WHITE,
                };
                if color_button(ui, &mut cval) {
                    apply = Some(SettingValue::Color(cval));
                }
            }
            SettingKind::Action { button } => {
                if ui.button(button).clicked() {
                    apply = Some(SettingValue::Bool(true));
                }
            }
            SettingKind::DpiStages {
                min,
                max,
                step,
                max_stages,
            } => {
                let mut d_val = match (scratch.as_ref(), current) {
                    (Some(SettingValue::DpiStages(d)), _) | (None, Some(SettingValue::DpiStages(d))) => {
                        d.clone()
                    }
                    _ => DpiStages {
                        stages: vec![400, 800, 1600],
                        active: 1,
                    },
                };
                ui.vertical(|ui| {
                    let mut changed = false;
                    let mut remove = None;
                    for (i, s) in d_val.stages.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .radio(d_val.active as usize == i, "")
                                .on_hover_text("Active stage")
                                .clicked()
                            {
                                d_val.active = i as u8;
                                changed = true;
                            }
                            let mut v = *s;
                            let r = ui.add(
                                egui::Slider::new(&mut v, *min..=*max)
                                    .step_by(*step as f64)
                                    .suffix(" DPI"),
                            );
                            if r.changed() {
                                *s = v;
                                changed = true;
                            }
                            if ui.small_button("×").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove
                        && d_val.stages.len() > 1
                    {
                        d_val.stages.remove(i);
                        d_val.active = d_val.active.min(d_val.stages.len() as u8 - 1);
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        if d_val.stages.len() < *max_stages as usize && ui.button("+ Add stage").clicked() {
                            let next = (d_val.stages.last().copied().unwrap_or(800) * 2).min(*max);
                            d_val.stages.push(next);
                            changed = true;
                        }
                        if changed {
                            *scratch = Some(SettingValue::DpiStages(d_val.clone()));
                        }
                        if scratch.is_some() && ui.button(RichText::new("Apply DPI").strong()).clicked() {
                            apply = Some(SettingValue::DpiStages(d_val.clone()));
                            *scratch = None;
                        }
                        if current.is_none() && scratch.is_none() {
                            ui.label(
                                RichText::new("Current DPI can't be read from this mouse; set it here.")
                                    .size(11.5)
                                    .color(col.muted),
                            );
                        }
                    });
                });
            }
        }
        if d.stored_on_device && !matches!(d.kind, SettingKind::Status | SettingKind::Action { .. }) {
            ui.label(
                RichText::new("on-device")
                    .size(10.5)
                    .color(c(embersync_core::Rgb::new(120, 120, 140))),
            )
            .on_hover_text("The device remembers this after you use “Save to device”, where available.");
        }
    });
    apply
}
