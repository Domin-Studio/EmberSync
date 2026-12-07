use crate::kit::{self, h};
use crate::pages;
use crate::preview::Previews;
use crate::style::{self, Colors, UiConfig};
use crate::tasks::Tasks;
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, vec2};
use egui_phosphor::regular as icon;
use embersync_core::effect::EffectDescriptor;
use embersync_core::ipc::{Client, FrameSnapshot, Request, Response, ServiceState};
use embersync_theme::InstalledTheme;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Devices,
    Cooling,
    Monitoring,
    Effects,
    Layout,
    Profiles,
    Integrations,
    Marketplace,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Devices => "Devices",
            Page::Cooling => "Cooling",
            Page::Monitoring => "Monitoring",
            Page::Effects => "Effects",
            Page::Layout => "Layout",
            Page::Profiles => "Profiles",
            Page::Integrations => "Integrations",
            Page::Marketplace => "Marketplace",
            Page::Settings => "Settings",
        }
    }
}

const NAV: [(&str, &[(Page, &str)]); 3] = [
    (
        "Lighting",
        &[
            (Page::Home, icon::HOUSE),
            (Page::Effects, icon::SPARKLE),
            (Page::Layout, icon::SQUARES_FOUR),
            (Page::Profiles, icon::USER_SWITCH),
        ],
    ),
    (
        "Hardware",
        &[
            (Page::Devices, icon::DEVICES),
            (Page::Cooling, icon::FAN),
            (Page::Monitoring, icon::CHART_LINE),
            (Page::Integrations, icon::PLUGS),
        ],
    ),
    (
        "Extend",
        &[
            (Page::Marketplace, icon::STOREFRONT),
            (Page::Settings, icon::GEAR),
        ],
    ),
];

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
    pub previews: Previews,
    /// Service private memory samples (MB), one per state refresh, for the dashboard sparkline.
    pub mem_history: VecDeque<f32>,
    /// Brightness to restore when the power toggle turns lighting back on.
    pub last_brightness: u8,
    title_bar_styled: bool,
    /// First-run check for RGB RAM that needs the one-time setup (done once per launch).
    ram_auto_checked: bool,
    pub devices: pages::devices::State,
    pub fx: pages::effects::State,
    pub layout: pages::layout::State,
    pub profiles: pages::profiles::State,
    pub integrations: pages::integrations::State,
    pub cooling: pages::cooling::State,
    pub monitoring: pages::monitoring::State,
    pub welcome_step: usize,
    pub palette: pages::palette::State,
    pub market: pages::market::State,
    pub settings: pages::settings::State,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ui_cfg = UiConfig::load();
        let (themes, theme_errors) =
            embersync_theme::list(&embersync_core::paths::themes_dir(), embersync_core::APP_VERSION);
        let active = themes
            .iter()
            .find(|t| t.theme.id == ui_cfg.theme)
            .or_else(|| {
                themes
                    .iter()
                    .find(|t| t.theme.id == embersync_theme::DEFAULT_THEME)
            })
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
            previews: Previews::default(),
            mem_history: VecDeque::with_capacity(120),
            last_brightness: 100,
            title_bar_styled: false,
            ram_auto_checked: false,
            devices: Default::default(),
            fx: Default::default(),
            layout: Default::default(),
            profiles: Default::default(),
            integrations: Default::default(),
            cooling: Default::default(),
            monitoring: Default::default(),
            welcome_step: 0,
            palette: Default::default(),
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
                self.refresh_effects();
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
            if self.mem_history.len() >= 120 {
                self.mem_history.pop_front();
            }
            self.mem_history
                .push_back(state.stats.private_bytes as f32 / 1_048_576.0);
            if state.lighting.brightness > 0 {
                self.last_brightness = state.lighting.brightness;
            }
            self.state = Some(state);
        }
    }

    pub fn refresh_effects(&mut self) {
        if let Some(Response::Effects { effects }) = self.call(Request::ListEffects) {
            self.effects = effects;
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            error: false,
            at: Instant::now(),
        });
    }

    pub fn toast_err(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            error: true,
            at: Instant::now(),
        });
    }

    pub fn tasks(&mut self) -> &Tasks {
        let ctx = self.ctx.clone();
        self.tasks.get_or_insert_with(|| Tasks::new(ctx))
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        if page == Page::Effects {
            self.refresh_effects();
        }
    }

    // ------------------------------------------------------------------ themes

    pub fn reload_themes(&mut self) {
        let (t, e) = embersync_theme::list(&embersync_core::paths::themes_dir(), embersync_core::APP_VERSION);
        self.themes = t;
        self.theme_errors = e;
    }

    fn style_title_bar(&mut self) {
        let c = &self.colors;
        crate::platform::style_title_bar(
            c.sidebar,
            c.text,
            c.border,
            c.raw.mode == embersync_theme::Mode::Dark,
        );
        self.title_bar_styled = true;
    }

    /// Apply a theme. Non-built-in themes start a 15 s trial that reverts unless confirmed.
    pub fn apply_theme(&mut self, id: &str, trial: bool) {
        let Some(t) = self.themes.iter().find(|t| t.theme.id == id).cloned() else {
            return;
        };
        style::apply(&self.ctx, &t.theme, t.dir.as_deref());
        self.colors = Colors::from_theme(&t.theme);
        self.style_title_bar();
        if trial && t.dir.is_some() {
            self.theme_trial = Some(ThemeTrial {
                previous: self.ui_cfg.theme.clone(),
                until: Instant::now() + Duration::from_secs(15),
            });
        } else {
            self.theme_trial = None;
        }
        self.ui_cfg.theme = id.to_string();
        self.ui_cfg.save();
    }

    /// Temporarily show a theme without saving (theme editor / previews).
    pub fn preview_theme(&mut self, theme: &embersync_theme::Theme) {
        style::apply(&self.ctx, theme, None);
        self.colors = Colors::from_theme(theme);
        self.style_title_bar();
    }

    pub fn end_preview(&mut self) {
        let id = self.ui_cfg.theme.clone();
        if let Some(t) = self.themes.iter().find(|t| t.theme.id == id).cloned() {
            style::apply(&self.ctx, &t.theme, t.dir.as_deref());
            self.colors = Colors::from_theme(&t.theme);
            self.style_title_bar();
        }
    }

    // ------------------------------------------------------------------ frame

    fn poll(&mut self) {
        while let Some(done) = self.tasks.as_ref().and_then(|t| t.rx.try_recv().ok()) {
            pages::market::on_done(self, done);
        }
        let now = Instant::now();
        if self.client.is_none() {
            if self
                .last_connect
                .is_none_or(|t| now.duration_since(t) > Duration::from_secs(3))
            {
                self.connect();
            }
            return;
        }
        if self
            .last_state
            .is_none_or(|t| now.duration_since(t) > Duration::from_secs(1))
        {
            self.refresh_state();
        }
        // First run with supported RGB RAM: start the one-time automatic setup (one UAC prompt).
        if !self.ram_auto_checked && self.state.is_some() {
            self.ram_auto_checked = true;
            let enabled = self.state.as_ref().is_some_and(|s| s.ram_lighting);
            if !enabled
                && !self.ui_cfg.ram_setup_declined
                && !embersync_hw::smbios::supported_rgb_ram().is_empty()
            {
                pages::integrations::begin_ram_setup(self);
            }
            // Set up before fan/temperature support existed: fetch the extra verified module (no prompt).
            let pawnio = embersync_core::paths::data_dir().join("pawnio");
            if pawnio.join(embersync_hw::pawnio::SMBUS_MODULE).is_file()
                && !pawnio.join(embersync_hw::pawnio::LPC_MODULE).is_file()
            {
                self.tasks().run(crate::tasks::Job::SensorModules);
            }
        }
        if matches!(self.page, Page::Home | Page::Layout)
            && self
                .last_frame
                .is_none_or(|t| now.duration_since(t) > Duration::from_millis(60))
        {
            self.last_frame = Some(now);
            if let Some(Response::Frame { frame }) = self.call(Request::GetFrame) {
                self.frame = Some(frame);
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        let collapsed = self.ui_cfg.nav_collapsed;
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(if collapsed { 20.0 } else { 18.0 });
            crate::widgets::logo(ui, 30.0);
            if !collapsed {
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(h("EmberSync", 18.0, col.text));
                    ui.label(RichText::new("Domin Studio").size(11.0).color(col.muted));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(icon::CARET_DOUBLE_LEFT).size(15.0).color(col.muted),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Collapse sidebar")
                        .clicked()
                    {
                        self.ui_cfg.nav_collapsed = true;
                        self.ui_cfg.save();
                    }
                });
            }
        });
        if collapsed {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(icon::CARET_DOUBLE_RIGHT)
                                .size(15.0)
                                .color(col.muted),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Expand sidebar")
                    .clicked()
                {
                    self.ui_cfg.nav_collapsed = false;
                    self.ui_cfg.save();
                }
            });
        }
        ui.add_space(16.0);
        for (group, items) in NAV {
            if !collapsed {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    kit::overline(ui, &col, group);
                });
                ui.add_space(2.0);
            }
            for (page, ic) in items {
                let selected = self.page == *page;
                let label = if collapsed { "" } else { page.title() };
                let r = nav_item(ui, &col, ic, label, selected);
                let r = if collapsed {
                    r.on_hover_text(page.title())
                } else {
                    r
                };
                if r.clicked() && !selected {
                    self.go(*page);
                }
            }
            ui.add_space(if collapsed { 10.0 } else { 12.0 });
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(12.0);
            let online = self.client.is_some() && self.state.is_some();
            if collapsed {
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let c = if online { col.success } else { col.danger };
                    let (r, resp) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, c);
                    resp.on_hover_text(if online {
                        "Service running"
                    } else {
                        "Service offline"
                    });
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(
                    RichText::new(format!("Version {}", embersync_core::APP_VERSION))
                        .size(11.0)
                        .color(col.muted.gamma_multiply(0.7)),
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                egui::Frame::new()
                    .fill(col.surface)
                    .stroke(Stroke::new(1.0, col.border))
                    .corner_radius(CornerRadius::same(col.radius.saturating_add(2)))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(150.0);
                        ui.vertical(|ui| match (&self.client, &self.state) {
                            (Some(_), Some(s)) => {
                                kit::status(ui, &col, col.success, "Service running");
                                ui.label(
                                    RichText::new(format!(
                                        "{} devices · {:.1} MB RAM",
                                        s.devices.len(),
                                        s.stats.private_bytes as f64 / 1_048_576.0
                                    ))
                                    .size(11.5)
                                    .color(col.muted),
                                );
                            }
                            _ => kit::status(ui, &col, col.danger, "Service offline"),
                        });
                    });
            });
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        let Some(st) = self.state.clone() else { return };
        ui.horizontal(|ui| {
            ui.set_height(40.0);
            ui.label(h(self.page.title(), 28.0, col.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = st
                    .profiles
                    .iter()
                    .find(|p| p.id == st.active_profile)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("top-profile")
                    .selected_text(
                        RichText::new(format!("{}   {name}", icon::USER_SWITCH)).font(kit::semibold(13.5)),
                    )
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for p in &st.profiles {
                            if ui.selectable_label(p.id == st.active_profile, &p.name).clicked()
                                && p.id != st.active_profile
                            {
                                self.send(Request::ActivateProfile { id: p.id.clone() });
                            }
                        }
                    });
                ui.label(RichText::new("Profile").size(12.0).color(col.muted));
                ui.add_space(16.0);
                let search = ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{}  Search   Ctrl K", icon::MAGNIFYING_GLASS))
                                .size(12.5)
                                .color(col.muted),
                        )
                        .fill(col.surface)
                        .stroke(Stroke::new(1.0, col.border))
                        .corner_radius(CornerRadius::same(16)),
                    )
                    .on_hover_text("Jump to a page, effect, device or profile");
                if search.clicked() {
                    self.palette.open = true;
                    self.palette.opened_at = Some(std::time::Instant::now());
                }
            });
        });
        ui.add_space(16.0);
    }

    /// The "now playing" bar: current effect, transport (rotation timer, previous, pause, next,
    /// shuffle), favourite, brightness and power. Always visible, like a media player.
    fn player_bar(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        let Some(st) = self.state.clone() else { return };
        let pb = st.playback.clone();
        let effect = st.lighting.base.effect.clone();
        let desc = self.effects.iter().find(|e| e.id == effect).cloned();
        let w = ui.available_width();
        ui.horizontal_centered(|ui| {
            ui.set_height(64.0);
            // ------------------------------------------------ current effect
            ui.allocate_ui_with_layout(
                vec2((w * 0.3).min(340.0), 56.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let (r, thumb) = ui.allocate_exact_size(vec2(72.0, 44.0), Sense::click());
                    if st.lighting.brightness == 0 {
                        ui.painter().rect_filled(r, 8.0, col.surface_alt);
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            icon::MOON,
                            egui::FontId::proportional(18.0),
                            col.muted,
                        );
                    } else if let Some(c) = self.previews.render("player", &st.lighting.base, 9, 5) {
                        kit::led_panel(ui.painter(), r, 9, 5, c, col.surface_alt);
                    }
                    if thumb
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Edit this effect")
                        .clicked()
                    {
                        self.go(Page::Effects);
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        let name = desc
                            .as_ref()
                            .map(|d| d.name.clone())
                            .unwrap_or_else(|| effect.clone());
                        ui.label(RichText::new(name).font(kit::semibold(14.0)).color(col.text));
                        let sub = match (&desc, pb.paused) {
                            (_, true) => "Paused".to_string(),
                            (Some(d), _) => d.category.clone(),
                            _ => String::new(),
                        };
                        ui.label(RichText::new(sub).size(11.5).color(col.muted));
                    });
                    let fav = pb.favorites.contains(&effect);
                    let star =
                        RichText::new(icon::STAR)
                            .size(17.0)
                            .color(if fav { col.warning } else { col.muted });
                    if ui
                        .add(egui::Button::new(star).frame(false))
                        .on_hover_text(if fav {
                            "Remove from favourites"
                        } else {
                            "Add to favourites (next / previous cycle through favourites)"
                        })
                        .clicked()
                    {
                        let mut p = pb.clone();
                        if fav {
                            p.favorites.retain(|f| *f != effect);
                        } else {
                            p.favorites.push(effect.clone());
                        }
                        self.send(Request::SetPlayback { playback: p });
                    }
                },
            );

            // ------------------------------------------------ transport (centred)
            let used = ui.min_rect().width();
            let transport_w = 300.0;
            ui.add_space(((w - transport_w) / 2.0 - used).max(8.0));
            let small = |glyph: &str, on: bool| {
                RichText::new(glyph)
                    .size(19.0)
                    .color(if on { col.accent } else { col.text })
            };
            // Rotation timer
            let timer_label = if pb.rotate_minutes > 0 {
                format!("{}  {} min", icon::TIMER, pb.rotate_minutes)
            } else {
                icon::TIMER.to_string()
            };
            let timer = ui
                .add(
                    egui::Button::new(
                        RichText::new(timer_label)
                            .size(if pb.rotate_minutes > 0 { 14.0 } else { 19.0 })
                            .color(if pb.rotate_minutes > 0 {
                                col.accent
                            } else {
                                col.text
                            }),
                    )
                    .frame(false),
                )
                .on_hover_text("Change effect automatically");
            egui::Popup::menu(&timer).show(|ui| {
                ui.label(RichText::new("Next effect every…").size(12.0).color(col.muted));
                for (m, label) in [
                    (0u16, "Off"),
                    (5, "5 minutes"),
                    (15, "15 minutes"),
                    (30, "30 minutes"),
                    (60, "1 hour"),
                ] {
                    if ui.selectable_label(pb.rotate_minutes == m, label).clicked() {
                        let mut p = pb.clone();
                        p.rotate_minutes = m;
                        self.send(Request::SetPlayback { playback: p });
                    }
                }
            });
            ui.add_space(10.0);
            if ui
                .add(egui::Button::new(small(icon::SKIP_BACK, false)).frame(false))
                .on_hover_text("Previous effect")
                .clicked()
            {
                self.send(Request::StepEffect { direction: -1 });
            }
            ui.add_space(8.0);
            // Big play / pause
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::click());
            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
            ui.painter()
                .circle_filled(r.center(), 22.0, col.accent.gamma_multiply(0.85 + 0.15 * hover));
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                if pb.paused { icon::PLAY } else { icon::PAUSE },
                egui::FontId::proportional(20.0),
                col.bg,
            );
            if resp
                .on_hover_text(if pb.paused {
                    "Resume animation"
                } else {
                    "Pause animation (freezes the current frame)"
                })
                .clicked()
            {
                let mut p = pb.clone();
                p.paused = !p.paused;
                self.send(Request::SetPlayback { playback: p });
            }
            ui.add_space(8.0);
            if ui
                .add(egui::Button::new(small(icon::SKIP_FORWARD, false)).frame(false))
                .on_hover_text("Next effect")
                .clicked()
            {
                self.send(Request::StepEffect { direction: 1 });
            }
            ui.add_space(10.0);
            if ui
                .add(egui::Button::new(small(icon::SHUFFLE, pb.shuffle)).frame(false))
                .on_hover_text(if pb.shuffle { "Shuffle on" } else { "Shuffle off" })
                .clicked()
            {
                let mut p = pb.clone();
                p.shuffle = !p.shuffle;
                self.send(Request::SetPlayback { playback: p });
            }

            // ------------------------------------------------ brightness + power (right)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut on = st.lighting.brightness > 0;
                if kit::toggle(ui, &col, &mut on)
                    .on_hover_text("Lights on / off")
                    .changed()
                {
                    let b = if on { self.last_brightness.max(10) } else { 0 };
                    self.send(Request::SetBrightness { brightness: b });
                }
                ui.label(RichText::new(icon::POWER).size(18.0).color(if on {
                    col.accent
                } else {
                    col.muted
                }));
                ui.add_space(14.0);
                let mut b = st.lighting.brightness;
                ui.spacing_mut().slider_width = 110.0;
                if ui
                    .add(egui::Slider::new(&mut b, 0..=100).show_value(false))
                    .on_hover_text(format!("Brightness {b}%"))
                    .changed()
                {
                    self.send(Request::SetBrightness { brightness: b });
                }
                ui.label(RichText::new(icon::SUN).size(18.0).color(col.muted));
            });
        });
    }

    fn disconnected(&mut self, ui: &mut egui::Ui) {
        let col = self.colors.clone();
        ui.vertical_centered(|ui| {
            ui.add_space(140.0);
            kit::icon_tile(ui, &col, icon::PLUGS, 72.0, col.accent);
            ui.add_space(14.0);
            ui.label(h("Connecting to the EmberSync service…", 22.0, col.text));
            ui.label(RichText::new(self.conn_error.clone().unwrap_or_default()).color(col.muted));
            ui.add_space(16.0);
            if kit::primary(ui, &col, "Start service").clicked() {
                crate::platform::ensure_service_running();
                self.connect();
            }
        });
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts
            .retain(|t| now.duration_since(t.at) < Duration::from_secs(if t.error { 8 } else { 4 }));
        if self.toasts.is_empty() {
            return;
        }
        let col = self.colors.clone();
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0))
            .show(ctx, |ui| {
                for t in &self.toasts {
                    let accent = if t.error { col.danger } else { col.success };
                    egui::Frame::new()
                        .fill(col.surface_alt)
                        .stroke(Stroke::new(1.0, col.border))
                        .corner_radius(CornerRadius::same(col.radius.saturating_add(4)))
                        .inner_margin(egui::Margin {
                            left: 14,
                            right: 16,
                            top: 12,
                            bottom: 12,
                        })
                        .shadow(egui::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: Color32::from_black_alpha(90),
                        })
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.horizontal(|ui| {
                                let ic = if t.error {
                                    icon::WARNING_CIRCLE
                                } else {
                                    icon::CHECK_CIRCLE
                                };
                                ui.label(RichText::new(ic).size(18.0).color(accent));
                                ui.label(RichText::new(&t.text).color(col.text));
                            });
                        });
                    ui.add_space(8.0);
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
        let col = self.colors.clone();
        let mut keep = false;
        let mut revert = false;
        egui::Window::new("Keep this theme?")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(kit::card_frame(&col, false).inner_margin(22.0))
            .show(ctx, |ui| {
                ui.label(h("Keep this theme?", 18.0, col.text));
                ui.label(
                    RichText::new(format!(
                        "Reverting to your previous theme in {} s.",
                        left.as_secs() + 1
                    ))
                    .color(col.muted),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    keep = kit::primary(ui, &col, "Keep theme").clicked();
                    revert = kit::ghost(ui, &col, "Revert").clicked();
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

pub fn nav_item(ui: &mut egui::Ui, col: &Colors, ic: &str, label: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered() || selected, 0.12);
    let p = ui.painter();
    let inner = rect.shrink2(vec2(12.0, 2.0));
    if hover > 0.0 {
        let fill = if selected { col.surface_alt } else { col.surface };
        p.rect_filled(
            inner,
            CornerRadius::same(col.radius.saturating_add(2)),
            fill.gamma_multiply(hover.max(0.5)),
        );
    }
    if selected {
        let bar = egui::Rect::from_min_size(
            egui::pos2(inner.left() + 2.0, inner.top() + 9.0),
            vec2(3.0, inner.height() - 18.0),
        );
        kit::gradient_rect(p, bar, &[col.accent, col.accent3]);
    }
    let fg = if selected { col.text } else { col.muted };
    p.text(
        inner.left_center() + vec2(16.0, 0.0),
        egui::Align2::LEFT_CENTER,
        ic,
        egui::FontId::proportional(19.0),
        if selected { col.accent } else { fg },
    );
    p.text(
        inner.left_center() + vec2(46.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        if selected {
            kit::semibold(14.5)
        } else {
            egui::FontId::proportional(14.5)
        },
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.title_bar_styled {
            self.style_title_bar();
        }
        self.poll();
        pages::monitoring::sample(self);
        let ctx = ui.ctx().clone();
        let col = self.colors.clone();
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(if self.ui_cfg.nav_collapsed { 76.0 } else { 220.0 })
            .frame(
                egui::Frame::new()
                    .fill(col.sidebar)
                    .stroke(Stroke::new(1.0, col.border)),
            )
            .show(ui, |ui| self.sidebar(ui));
        if self.client.is_some() && self.state.is_some() {
            egui::Panel::bottom("player")
                .resizable(false)
                .exact_size(76.0)
                .frame(
                    egui::Frame::new()
                        .fill(col.sidebar)
                        .stroke(Stroke::new(1.0, col.border))
                        .inner_margin(egui::Margin {
                            left: 20,
                            right: 24,
                            top: 6,
                            bottom: 6,
                        }),
                )
                .show(ui, |ui| self.player_bar(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(col.bg).inner_margin(egui::Margin {
                left: 32,
                right: 32,
                top: 20,
                bottom: 20,
            }))
            .show(ui, |ui| {
                if let Some([a, b]) = col.bg_gradient {
                    crate::widgets::paint_vertical_gradient(ui, ui.max_rect().expand(32.0), a, b);
                }
                if self.client.is_none() || self.state.is_none() {
                    self.disconnected(ui);
                    return;
                }
                self.top_bar(ui);
                match self.page {
                    Page::Home => pages::home::show(self, ui),
                    Page::Devices => pages::devices::show(self, ui),
                    Page::Effects => pages::effects::show(self, ui),
                    Page::Layout => pages::layout::show(self, ui),
                    Page::Profiles => pages::profiles::show(self, ui),
                    Page::Integrations => pages::integrations::show(self, ui),
                    Page::Cooling => pages::cooling::show(self, ui),
                    Page::Monitoring => pages::monitoring::show(self, ui),
                    Page::Marketplace => pages::market::show(self, ui),
                    Page::Settings => pages::settings::show(self, ui),
                }
            });
        pages::market::modals(self, &ctx);
        pages::market::installed_prompt(self, &ctx);
        pages::welcome::show(self, &ctx);
        pages::palette::show(self, &ctx);
        self.theme_trial_ui(&ctx);
        self.toasts_ui(&ctx);
        // Live pages animate at ~30 fps; everything else refreshes once per second. Nothing is
        // drawn while the window is minimised.
        let next = match self.page {
            Page::Home | Page::Effects | Page::Layout => 33,
            Page::Monitoring | Page::Cooling => 500,
            _ => 1000,
        };
        ctx.request_repaint_after(Duration::from_millis(next));
    }
}
