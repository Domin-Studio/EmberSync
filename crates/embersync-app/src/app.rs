use crate::pages;
use crate::style::{self, Colors, UiConfig};
use crate::tasks::Tasks;
use crate::widgets;
use eframe::egui::{self, Color32, RichText};
use egui_phosphor::regular as icon;
use embersync_core::effect::EffectDescriptor;
use embersync_core::ipc::{Client, FrameSnapshot, Request, Response, ServiceState};
use embersync_theme::InstalledTheme;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Devices,
    Effects,
    Layout,
    Profiles,
    Integrations,
    Marketplace,
    Settings,
}

impl Page {
    const ALL: [(Page, &'static str, &'static str); 8] = [
        (Page::Home, icon::HOUSE, "Home"),
        (Page::Devices, icon::DEVICES, "Devices"),
        (Page::Effects, icon::SPARKLE, "Effects"),
        (Page::Layout, icon::SQUARES_FOUR, "Layout"),
        (Page::Profiles, icon::USER_SWITCH, "Profiles"),
        (Page::Integrations, icon::PLUGS, "Integrations"),
        (Page::Marketplace, icon::STOREFRONT, "Marketplace"),
        (Page::Settings, icon::GEAR, "Settings"),
    ];
}

pub struct ThemeTrial {
    pub previous: String,
    pub until: Instant,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    client: Option<Client>,
    pub conn_error: Option<String>,
    last_connect: Option<Instant>,
    pub state: Option<Box<ServiceState>>,
    pub effects: Vec<EffectDescriptor>,
    last_state: Option<Instant>,
    pub frame: Option<FrameSnapshot>,
    last_frame: Option<Instant>,
    pub page: Page,
    pub ui_cfg: UiConfig,
    pub colors: Colors,
    pub themes: Vec<InstalledTheme>,
    pub theme_errors: Vec<String>,
    pub theme_trial: Option<ThemeTrial>,
    pub toasts: Vec<Toast>,
    tasks: Option<Tasks>,
    pub ctx: egui::Context,
    pub devices: pages::devices::State,
    pub fx: pages::effects::State,
    pub layout: pages::layout::State,
    pub profiles: pages::profiles::State,
    pub integrations: pages::integrations::State,
    pub market: pages::market::State,
    pub settings: pages::settings::State,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ui_cfg = UiConfig::load();
        let (themes, theme_errors) = embersync_theme::list(&embersync_core::paths::themes_dir(), embersync_core::APP_VERSION);
        let active = themes
            .iter()
            .find(|t| t.theme.id == ui_cfg.theme)
            .or_else(|| themes.iter().find(|t| t.theme.id == embersync_theme::DEFAULT_THEME))
            .cloned()
            .expect("built-in default theme");
        style::apply(&cc.egui_ctx, &active.theme, active.dir.as_deref());
        let mut app = Self {
            client: None,
            conn_error: None,
            last_connect: None,
            state: None,
            effects: Vec::new(),
            last_state: None,
            frame: None,
            last_frame: None,
            page: Page::Home,
            colors: Colors::from_theme(&active.theme),
            ui_cfg,
            themes,
            theme_errors,
            theme_trial: None,
            toasts: Vec::new(),
            tasks: None,
            ctx: cc.egui_ctx.clone(),
            devices: Default::default(),
            fx: Default::default(),
            layout: Default::default(),
            profiles: Default::default(),
            integrations: Default::default(),
            market: Default::default(),
            settings: Default::default(),
        };
        app.connect();
        app
    }

    // ------------------------------------------------------------------ service connection

    fn connect(&mut self) {
        self.last_connect = Some(Instant::now());
        match Client::connect(Duration::from_millis(1500)) {
            Ok(c) => {
                self.client = Some(c);
                self.conn_error = None;
                self.refresh_state();
                if let Some(Response::Effects { effects }) = self.call(Request::ListEffects) {
                    self.effects = effects;
                }
            }
            Err(e) => self.conn_error = Some(e.to_string()),
        }
    }

    /// Raw call. On transport failure the connection is dropped and re-established later.
    pub fn call(&mut self, req: Request) -> Option<Response> {
        let c = self.client.as_mut()?;
        match c.call(&req) {
            Ok(r) => Some(r),
            Err(e) => {
                self.client = None;
                self.conn_error = Some(format!("lost connection to the EmberSync service: {e}"));
                None
            }
        }
    }

    /// Call that shows errors as a toast and refreshes state afterwards. Returns true on success.
    pub fn send(&mut self, req: Request) -> bool {
        let ok = match self.call(req) {
            Some(Response::Error { message }) => {
                self.toast_err(message);
                false
            }
            Some(_) => true,
            None => false,
        };
        self.refresh_state();
        ok
    }

    pub fn refresh_state(&mut self) {
        self.last_state = Some(Instant::now());
        if let Some(Response::State { state }) = self.call(Request::GetState) {
            self.state = Some(state);
        }
    }

    pub fn refresh_effects(&mut self) {
        if let Some(Response::Effects { effects }) = self.call(Request::ListEffects) {
            self.effects = effects;
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), error: false, at: Instant::now() });
    }

    pub fn toast_err(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), error: true, at: Instant::now() });
    }

    pub fn tasks(&mut self) -> &Tasks {
        let ctx = self.ctx.clone();
        self.tasks.get_or_insert_with(|| Tasks::new(ctx))
    }

    // ------------------------------------------------------------------ themes

    pub fn reload_themes(&mut self) {
        let (t, e) = embersync_theme::list(&embersync_core::paths::themes_dir(), embersync_core::APP_VERSION);
        self.themes = t;
        self.theme_errors = e;
    }

    /// Apply a theme. Non-built-in themes start a 15 s trial that reverts unless confirmed.
    pub fn apply_theme(&mut self, id: &str, trial: bool) {
        let Some(t) = self.themes.iter().find(|t| t.theme.id == id).cloned() else { return };
        style::apply(&self.ctx, &t.theme, t.dir.as_deref());
        self.colors = Colors::from_theme(&t.theme);
        if trial && t.dir.is_some() {
            self.theme_trial = Some(ThemeTrial { previous: self.ui_cfg.theme.clone(), until: Instant::now() + Duration::from_secs(15) });
        } else {
            self.theme_trial = None;
        }
        self.ui_cfg.theme = id.to_string();
        self.ui_cfg.save();
    }

    /// Temporarily show a theme without saving (marketplace/installed previews).
    pub fn preview_theme(&mut self, theme: &embersync_theme::Theme) {
        style::apply(&self.ctx, theme, None);
        self.colors = Colors::from_theme(theme);
    }

    pub fn end_preview(&mut self) {
        let id = self.ui_cfg.theme.clone();
        if let Some(t) = self.themes.iter().find(|t| t.theme.id == id).cloned() {
            style::apply(&self.ctx, &t.theme, t.dir.as_deref());
            self.colors = Colors::from_theme(&t.theme);
        }
    }

    // ------------------------------------------------------------------ frame

    fn poll(&mut self) {
        while let Some(done) = self.tasks.as_ref().and_then(|t| t.rx.try_recv().ok()) {
            pages::market::on_done(self, done);
        }
        let now = Instant::now();
        if self.client.is_none() {
            if self.last_connect.is_none_or(|t| now.duration_since(t) > Duration::from_secs(3)) {
                self.connect();
            }
            return;
        }
        // State refresh: once per second while the window is shown (battery, errors, stats).
        if self.last_state.is_none_or(|t| now.duration_since(t) > Duration::from_secs(1)) {
            self.refresh_state();
        }
        // Live LED preview only on pages that show it, ~12 fps.
        if matches!(self.page, Page::Home | Page::Layout)
            && self.last_frame.is_none_or(|t| now.duration_since(t) > Duration::from_millis(80))
        {
            self.last_frame = Some(now);
            if let Some(Response::Frame { frame }) = self.call(Request::GetFrame) {
                self.frame = Some(frame);
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            widgets::logo(ui, 28.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("EmberSync").strong().size(18.0).color(col.text));
                ui.label(RichText::new("by Domin Studio").size(11.0).color(col.muted));
            });
        });
        ui.add_space(18.0);
        for (page, ic, label) in Page::ALL {
            let selected = self.page == page;
            if widgets::nav_item(ui, &col, ic, label, selected).clicked() && !selected {
                self.page = page;
                if page == Page::Effects {
                    self.refresh_effects();
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(10.0);
            let (dot, text) = match (&self.client, &self.state) {
                (Some(_), Some(s)) => (col.success, format!("Service running · {} devices", s.devices.len())),
                _ => (col.danger, "Service not connected".to_string()),
            };
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(RichText::new("●").color(dot));
                ui.label(RichText::new(text).size(11.5).color(col.muted));
            });
            if let Some(s) = &self.state {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(format!(
                            "Service RAM {:.1} MB",
                            s.stats.private_bytes as f64 / 1_048_576.0
                        ))
                        .size(11.0)
                        .color(col.muted),
                    );
                });
            }
        });
    }

    fn disconnected(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        ui.vertical_centered(|ui| {
            ui.add_space(120.0);
            ui.label(RichText::new(icon::PLUGS).size(48.0).color(col.muted));
            ui.heading("The EmberSync service isn't running");
            ui.label(RichText::new(self.conn_error.clone().unwrap_or_default()).color(col.muted));
            ui.add_space(12.0);
            if ui.button(format!("{}  Start service", icon::POWER)).clicked() {
                crate::platform::ensure_service_running();
                self.connect();
            }
        });
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| now.duration_since(t.at) < Duration::from_secs(if t.error { 8 } else { 4 }));
        if self.toasts.is_empty() {
            return;
        }
        let col = self.colors.clone();
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
            .show(ctx, |ui| {
                for t in &self.toasts {
                    egui::Frame::new()
                        .fill(col.surface_alt)
                        .stroke(egui::Stroke::new(1.0, if t.error { col.danger } else { col.accent }))
                        .corner_radius(col.radius)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            let ic = if t.error { icon::WARNING } else { icon::CHECK_CIRCLE };
                            ui.label(RichText::new(format!("{ic}  {}", t.text)).color(col.text));
                        });
                    ui.add_space(6.0);
                }
            });
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn theme_trial_ui(&mut self, ctx: &egui::Context) {
        let Some(trial) = &self.theme_trial else { return };
        let left = trial.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            let prev = trial.previous.clone();
            self.theme_trial = None;
            self.apply_theme(&prev, false);
            self.toast("Theme reverted (not confirmed).");
            return;
        }
        let mut keep = false;
        let mut revert = false;
        egui::Window::new("Keep this theme?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(format!("Reverting to the previous theme in {} s unless you keep it.", left.as_secs() + 1));
                ui.horizontal(|ui| {
                    keep = ui.button("Keep theme").clicked();
                    revert = ui.button("Revert now").clicked();
                });
            });
        if keep {
            self.theme_trial = None;
        } else if revert {
            let prev = self.theme_trial.take().map(|t| t.previous).unwrap_or_default();
            self.apply_theme(&prev, false);
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        let ctx = ui.ctx().clone();
        let col = self.colors.clone();
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(212.0)
            .frame(egui::Frame::new().fill(col.sidebar).stroke(egui::Stroke::new(1.0, col.border)))
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(col.bg).inner_margin(egui::Margin::symmetric(26, 20)))
            .show(ui, |ui| {
                if let Some([a, b]) = col.bg_gradient {
                    widgets::paint_vertical_gradient(ui, ui.max_rect().expand(26.0), a, b);
                }
                if self.client.is_none() || self.state.is_none() {
                    self.disconnected(ui);
                    return;
                }
                match self.page {
                    Page::Home => pages::home::show(self, ui),
                    Page::Devices => pages::devices::show(self, ui),
                    Page::Effects => pages::effects::show(self, ui),
                    Page::Layout => pages::layout::show(self, ui),
                    Page::Profiles => pages::profiles::show(self, ui),
                    Page::Integrations => pages::integrations::show(self, ui),
                    Page::Marketplace => pages::market::show(self, ui),
                    Page::Settings => pages::settings::show(self, ui),
                }
            });
        pages::market::modals(self, &ctx);
        self.theme_trial_ui(&ctx);
        self.toasts_ui(&ctx);
        // Keep state fresh while visible; no continuous repaint otherwise.
        let next = if matches!(self.page, Page::Home | Page::Layout) { 80 } else { 1000 };
        ctx.request_repaint_after(Duration::from_millis(next));
        let _ = Color32::TRANSPARENT;
    }
}
