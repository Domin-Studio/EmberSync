//! Command palette (Ctrl+K): type to jump to a page, effect, device or profile, or run an action.

use crate::app::{App, Page};
use crate::kit;
use crate::pages::devices::kind_icon;
use eframe::egui::{self, RichText, Sense, vec2};
use egui_phosphor::regular as icon;
use embersync_core::effect::EffectSpec;
use embersync_core::ipc::Request;

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// When it opened: the click or key that opened it must not immediately count as "click outside".
    pub opened_at: Option<std::time::Instant>,
    query: String,
    selected: usize,
}

#[derive(Clone)]
enum Action {
    Go(Page),
    Effect(String),
    Device(embersync_core::device::DeviceId),
    Profile(String),
    TogglePause,
    Next,
    LightsOff,
    LightsOn,
}

struct Item {
    glyph: &'static str,
    title: String,
    kind: &'static str,
    action: Action,
}

fn items(app: &App) -> Vec<Item> {
    let mut v = Vec::new();
    for (page, glyph) in [
        (Page::Home, icon::HOUSE),
        (Page::Effects, icon::SPARKLE),
        (Page::Layout, icon::SQUARES_FOUR),
        (Page::Profiles, icon::USER_SWITCH),
        (Page::Devices, icon::DEVICES),
        (Page::Cooling, icon::FAN),
        (Page::Monitoring, icon::CHART_LINE),
        (Page::Integrations, icon::PLUGS),
        (Page::Marketplace, icon::STOREFRONT),
        (Page::Settings, icon::GEAR),
    ] {
        v.push(Item {
            glyph,
            title: page.title().into(),
            kind: "Page",
            action: Action::Go(page),
        });
    }
    if let Some(st) = &app.state {
        let paused = st.playback.paused;
        v.push(Item {
            glyph: if paused { icon::PLAY } else { icon::PAUSE },
            title: if paused {
                "Resume animation".into()
            } else {
                "Pause animation".into()
            },
            kind: "Action",
            action: Action::TogglePause,
        });
        v.push(Item {
            glyph: icon::SKIP_FORWARD,
            title: "Next effect".into(),
            kind: "Action",
            action: Action::Next,
        });
        if st.lighting.brightness > 0 {
            v.push(Item {
                glyph: icon::MOON,
                title: "Lights off".into(),
                kind: "Action",
                action: Action::LightsOff,
            });
        } else {
            v.push(Item {
                glyph: icon::SUN,
                title: "Lights on".into(),
                kind: "Action",
                action: Action::LightsOn,
            });
        }
        for p in &st.profiles {
            v.push(Item {
                glyph: icon::USER_SWITCH,
                title: p.name.clone(),
                kind: "Profile",
                action: Action::Profile(p.id.clone()),
            });
        }
        for d in &st.devices {
            v.push(Item {
                glyph: kind_icon(d.info.kind),
                title: d.display_name.clone(),
                kind: "Device",
                action: Action::Device(d.info.id.clone()),
            });
        }
    }
    for e in &app.effects {
        v.push(Item {
            glyph: icon::SPARKLE,
            title: e.name.clone(),
            kind: "Effect",
            action: Action::Effect(e.id.clone()),
        });
    }
    v
}

/// Simple fuzzy score: all query words must appear; earlier and prefix matches score higher.
fn score(title: &str, kind: &str, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let t = title.to_lowercase();
    let mut s = 0;
    for w in q.to_lowercase().split_whitespace() {
        match t.find(w) {
            Some(0) => s += 30,
            Some(i) => s += 20 - (i as i32).min(15),
            None if kind.to_lowercase().starts_with(w) => s += 5,
            None => return None,
        }
    }
    Some(s)
}

fn run(app: &mut App, a: Action) {
    let Some(st) = app.state.clone() else { return };
    match a {
        Action::Go(p) => app.go(p),
        Action::Effect(id) => {
            let mut lighting = st.lighting;
            lighting.base = EffectSpec::new(&id);
            app.send(Request::SetLighting { lighting });
            app.go(Page::Effects);
        }
        Action::Device(id) => {
            app.devices.selected = Some(id);
            app.go(Page::Devices);
        }
        Action::Profile(id) => {
            app.send(Request::ActivateProfile { id });
        }
        Action::TogglePause => {
            let mut p = st.playback;
            p.paused = !p.paused;
            app.send(Request::SetPlayback { playback: p });
        }
        Action::Next => {
            app.send(Request::StepEffect { direction: 1 });
        }
        Action::LightsOff => {
            app.send(Request::SetBrightness { brightness: 0 });
        }
        Action::LightsOn => {
            let b = app.last_brightness.max(10);
            app.send(Request::SetBrightness { brightness: b });
        }
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
        app.palette.open = !app.palette.open;
        app.palette.opened_at = Some(std::time::Instant::now());
        app.palette.query.clear();
        app.palette.selected = 0;
    }
    if !app.palette.open {
        return;
    }
    let col = app.colors.clone();
    let all = items(app);
    let mut hits: Vec<(i32, &Item)> = all
        .iter()
        .filter_map(|it| score(&it.title, it.kind, &app.palette.query).map(|s| (s, it)))
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    hits.truncate(9);
    let (up, down, enter, esc) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowUp),
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if down {
        app.palette.selected = (app.palette.selected + 1).min(hits.len().saturating_sub(1));
    }
    if up {
        app.palette.selected = app.palette.selected.saturating_sub(1);
    }
    let mut chosen: Option<Action> = None;
    if enter && let Some((_, it)) = hits.get(app.palette.selected) {
        chosen = Some(it.action.clone());
    }
    let frame = egui::Frame::new()
        .fill(col.surface)
        .stroke(egui::Stroke::new(1.0, col.border))
        .corner_radius(14.0)
        .inner_margin(14.0);
    let resp = egui::Modal::new(egui::Id::NULL.with("palette"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(520.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::MAGNIFYING_GLASS).size(18.0).color(col.muted));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut app.palette.query)
                        .hint_text("Jump to a page, effect, device or profile…")
                        .frame(egui::Frame::NONE)
                        .font(egui::FontId::proportional(16.0))
                        .desired_width(460.0),
                );
                r.request_focus();
                if r.changed() {
                    app.palette.selected = 0;
                }
            });
            ui.separator();
            if hits.is_empty() {
                ui.label(RichText::new("No matches.").color(col.muted));
            }
            for (i, (_, it)) in hits.iter().enumerate() {
                let sel = i == app.palette.selected;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                if sel || r.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        if sel {
                            col.accent.gamma_multiply(0.18)
                        } else {
                            col.surface_alt
                        },
                    );
                }
                ui.painter().text(
                    rect.left_center() + vec2(12.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    it.glyph,
                    egui::FontId::proportional(17.0),
                    if sel { col.accent } else { col.muted },
                );
                ui.painter().text(
                    rect.left_center() + vec2(40.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    &it.title,
                    kit::semibold(13.5),
                    col.text,
                );
                ui.painter().text(
                    rect.right_center() - vec2(12.0, 0.0),
                    egui::Align2::RIGHT_CENTER,
                    it.kind,
                    egui::FontId::proportional(11.5),
                    col.muted,
                );
                if r.clicked() {
                    chosen = Some(it.action.clone());
                }
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("↑ ↓ to choose · Enter to open · Esc to close")
                    .size(11.0)
                    .color(col.muted),
            );
        });
    let settled = app
        .palette
        .opened_at
        .is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(250));
    if (resp.should_close() && settled) || esc {
        app.palette.open = false;
    }
    if let Some(a) = chosen {
        app.palette.open = false;
        run(app, a);
    }
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn fuzzy_score_ranks_prefix_first_and_needs_every_word() {
        assert!(
            score("Rainbow wave", "Effect", "rain").unwrap()
                > score("Colour wave", "Effect", "wave").unwrap()
        );
        assert!(score("Rainbow wave", "Effect", "rain wave").is_some());
        assert!(score("Rainbow wave", "Effect", "fire").is_none());
        assert!(score("Gaming", "Profile", "prof").is_some(), "kind matches too");
    }
}
