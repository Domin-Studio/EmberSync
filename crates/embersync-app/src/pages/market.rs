use crate::app::App;
use crate::tasks::{Done, Job};
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_phosphor::regular as icon;
use embersync_core::ipc::{Request, Response};
use embersync_market::{Catalogue, CatalogueKind, Entry, FetchInfo, ListingStatus, Market};
use embersync_plugin::install::{self, InstallPlan, InstallSource};
use embersync_plugin::package::{ValidatedPlugin, validate_plugin_dir, validate_plugin_package};
use embersync_plugin::permissions::Permission;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Plugins,
    Themes,
    Installed,
    Updates,
    Developer,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Sort {
    #[default]
    Featured,
    Name,
    Recent,
    Stars,
}

struct Review {
    v: ValidatedPlugin,
    source: InstallSource,
    plan: InstallPlan,
    missing: Vec<String>,
    granted: BTreeSet<String>,
    listing: Option<ListingStatus>,
}

#[derive(Default)]
pub struct State {
    tab: Tab,
    query: String,
    category: Option<String>,
    sort: Sort,
    plugins: Option<Result<(Catalogue, FetchInfo), String>>,
    themes: Option<Result<(Catalogue, FetchInfo), String>>,
    loading: HashSet<&'static str>,
    detail: Option<(CatalogueKind, String)>,
    images: HashMap<String, Result<egui::TextureHandle, String>>,
    review: Option<Review>,
    busy: Option<String>,
    log_for: Option<(String, Vec<String>)>,
    editor: Option<embersync_theme::Theme>,
    previewing: bool,
    /// Just-installed plugin: (name, first effect id) for the "try it now?" prompt.
    just_installed: Option<(String, Option<String>)>,
}

fn plugins_root() -> std::path::PathBuf {
    embersync_core::paths::plugins_dir()
}

fn status_color(app: &App, s: ListingStatus) -> egui::Color32 {
    match s {
        ListingStatus::Verified => app.colors.success,
        ListingStatus::Community => app.colors.accent2,
        ListingStatus::Unverified => app.colors.warning,
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    widgets::page_title(
        ui,
        &col,
        "Marketplace",
        "Community plugins and themes, hosted on GitHub. Free, no account needed.",
    );
    ui.horizontal(|ui| {
        let tabs = [
            Tab::Plugins,
            Tab::Themes,
            Tab::Installed,
            Tab::Updates,
            Tab::Developer,
        ];
        let labels = [
            format!("{}  Plugins", icon::PUZZLE_PIECE),
            format!("{}  Themes", icon::PALETTE),
            format!("{}  Installed", icon::STACK),
            format!("{}  Updates", icon::ARROWS_CLOCKWISE),
            format!("{}  Developer", icon::CODE),
        ];
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = tabs.iter().position(|t| *t == app.market.tab).unwrap_or(0);
        if let Some(i) = crate::kit::segmented(ui, &col, &refs, cur) {
            app.market.tab = tabs[i];
            app.market.detail = None;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::kit::ghost(ui, &col, &format!("{}  Import theme…", icon::PALETTE)).clicked() {
                sideload_theme(app);
            }
            if crate::kit::ghost(ui, &col, &format!("{}  Import plugin…", icon::DOWNLOAD_SIMPLE)).clicked()
            {
                sideload_plugin(app);
            }
        });
    });
    ui.separator();
    if let Some(b) = app.market.busy.clone() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(b);
        });
    }
    match app.market.tab {
        Tab::Plugins => browse(app, ui, CatalogueKind::Plugins),
        Tab::Themes => browse(app, ui, CatalogueKind::Themes),
        Tab::Installed => installed(app, ui),
        Tab::Updates => updates(app, ui),
        Tab::Developer => developer(app, ui),
    }
}

fn ensure_catalogue(app: &mut App, kind: CatalogueKind, force: bool) {
    let key = if kind == CatalogueKind::Plugins {
        "plugins"
    } else {
        "themes"
    };
    let have = if kind == CatalogueKind::Plugins {
        app.market.plugins.is_some()
    } else {
        app.market.themes.is_some()
    };
    if (have && !force) || app.market.loading.contains(key) {
        return;
    }
    app.market.loading.insert(key);
    app.tasks().run(Job::Catalogue { kind, force });
}

fn browse(app: &mut App, ui: &mut egui::Ui, kind: CatalogueKind) {
    let col = app.colors.clone();
    ensure_catalogue(app, kind, false);
    let data = if kind == CatalogueKind::Plugins {
        app.market.plugins.clone()
    } else {
        app.market.themes.clone()
    };
    ui.horizontal(|ui| {
        ui.label(icon::MAGNIFYING_GLASS);
        ui.add(
            egui::TextEdit::singleline(&mut app.market.query)
                .hint_text("Search by name, author or tag")
                .desired_width(260.0),
        );
        if let Some(Ok((c, _))) = &data {
            egui::ComboBox::from_id_salt("cat")
                .selected_text(
                    app.market
                        .category
                        .clone()
                        .unwrap_or_else(|| "All categories".into()),
                )
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.market.category.is_none(), "All categories")
                        .clicked()
                    {
                        app.market.category = None;
                    }
                    for cat in c.categories() {
                        if ui
                            .selectable_label(app.market.category.as_deref() == Some(&cat), &cat)
                            .clicked()
                        {
                            app.market.category = Some(cat.clone());
                        }
                    }
                });
            let has_stars = c.entries.iter().any(|e| e.stars.is_some());
            egui::ComboBox::from_id_salt("sort")
                .selected_text(match app.market.sort {
                    Sort::Featured => "Featured first",
                    Sort::Name => "Name",
                    Sort::Recent => "Recently updated",
                    Sort::Stars => "GitHub stars",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.market.sort, Sort::Featured, "Featured first");
                    ui.selectable_value(&mut app.market.sort, Sort::Recent, "Recently updated");
                    ui.selectable_value(&mut app.market.sort, Sort::Name, "Name");
                    // Popularity only where a reliable signal exists in the catalogue.
                    if has_stars {
                        ui.selectable_value(&mut app.market.sort, Sort::Stars, "GitHub stars");
                    }
                });
        }
        if ui.button(format!("{}  Refresh", icon::ARROW_CLOCKWISE)).clicked() {
            ensure_catalogue(app, kind, true);
        }
    });
    ui.add_space(8.0);
    match data {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading catalogue from GitHub…");
            });
        }
        Some(Err(e)) => {
            widgets::card(ui, &col, |ui| {
                if e.contains("404") || e.contains("not published") {
                    ui.label(
                        RichText::new("The official catalogue hasn't been published yet.")
                            .strong()
                            .color(col.text),
                    );
                    ui.label(RichText::new("You can still install plugins and themes manually with “Import…”, or build your own in the Developer tab.").color(col.muted));
                } else {
                    ui.label(
                        RichText::new(format!("{}  Could not load the catalogue: {e}", icon::WARNING))
                            .color(col.warning),
                    );
                }
            });
        }
        Some(Ok((cat, info))) => {
            if let Some(w) = &info.warning {
                ui.label(RichText::new(format!("{}  {w}", icon::WARNING)).color(col.warning));
            }
            if let Some((k, id)) = app.market.detail.clone()
                && k == kind
                && let Some(e) = cat.entries.iter().find(|e| e.id == id).cloned()
            {
                detail(app, ui, kind, &e);
                return;
            }
            let mut list = cat.search(&app.market.query, app.market.category.as_deref());
            match app.market.sort {
                Sort::Featured => list.sort_by_key(|e| (!e.featured, e.name.to_lowercase())),
                Sort::Name => list.sort_by_key(|e| e.name.to_lowercase()),
                Sort::Recent => list.sort_by(|a, b| b.release.published.cmp(&a.release.published)),
                Sort::Stars => list.sort_by_key(|e| std::cmp::Reverse(e.stars.unwrap_or(0))),
            }
            if app.market.query.is_empty() && app.market.category.is_none() && list.len() >= 2 {
                spotlight(app, ui, kind, &list);
            }
            if cat.entries.is_empty() {
                let what = if kind == CatalogueKind::Plugins {
                    "plugins"
                } else {
                    "themes"
                };
                crate::kit::card_frame(&col, false).inner_margin(28.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        crate::kit::icon_tile(ui, &col, if kind == CatalogueKind::Plugins { icon::PUZZLE_PIECE } else { icon::PALETTE }, 56.0, col.accent);
                        ui.add_space(8.0);
                        ui.label(crate::kit::h(format!("No community {what} yet"), 19.0, col.text));
                        ui.label(RichText::new(format!("The marketplace is open — publish your {what} on GitHub and they'll appear here for everyone.")).color(col.muted));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_space((ui.available_width() - 360.0).max(0.0) / 2.0);
                            if crate::kit::primary(ui, &col, &format!("{}  How to make {what}", icon::BOOK_OPEN)).clicked() {
                                crate::platform::open_url(&format!("https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/{what}/README.md"));
                            }
                            if crate::kit::ghost(ui, &col, &format!("{}  Developer tools", icon::CODE)).clicked() {
                                app.market.tab = Tab::Developer;
                            }
                        });
                    });
                });
                return;
            }
            if list.is_empty() {
                ui.label(RichText::new("Nothing matches your search.").color(col.muted));
            }
            egui::ScrollArea::vertical()
                .id_salt("market-list")
                .show(ui, |ui| {
                    for e in list {
                        let e = e.clone();
                        widgets::card(ui, &col, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&e.name).size(17.0).strong().color(col.text));
                                        widgets::badge(ui, e.status.label(), status_color(app, e.status));
                                        if e.featured {
                                            widgets::badge(ui, "Featured", col.accent);
                                        }
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "by {} · v{} · {}",
                                            e.author, e.release.version, e.category
                                        ))
                                        .size(12.0)
                                        .color(col.muted),
                                    );
                                    ui.label(RichText::new(&e.description).color(col.text));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Details").clicked() {
                                        app.market.detail = Some((kind, e.id.clone()));
                                    }
                                });
                            });
                        });
                        ui.add_space(6.0);
                    }
                });
        }
    }
}

fn detail(app: &mut App, ui: &mut egui::Ui, kind: CatalogueKind, e: &Entry) {
    let col = app.colors.clone();
    if ui.button(format!("{}  Back", icon::X)).clicked() {
        app.market.detail = None;
        return;
    }
    egui::ScrollArea::vertical().id_salt("market-detail").show(ui, |ui| {
        widgets::card(ui, &col, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&e.name).size(22.0).strong().color(col.text));
                widgets::badge(ui, e.status.label(), status_color(app, e.status));
            });
            ui.label(RichText::new(format!("by {} · version {} · needs EmberSync {}+", e.author, e.release.version, e.min_embersync)).color(col.muted));
            ui.label(&e.description);
            let disclaimer = match e.status {
                ListingStatus::Verified => "Maintained by Domin Studio.",
                ListingStatus::Community => "Third-party. The listed release was reviewed when added to the catalogue — this is not a security audit.",
                ListingStatus::Unverified => "Listed but not reviewed. Install only if you trust the author.",
            };
            ui.label(RichText::new(disclaimer).size(12.0).color(status_color(app, e.status)));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = if kind == CatalogueKind::Plugins { "Install" } else { "Install theme" };
                if ui.button(RichText::new(format!("{}  {label}", icon::DOWNLOAD_SIMPLE)).strong()).clicked() && app.market.busy.is_none() {
                    app.market.busy = Some(format!("Downloading {} from GitHub…", e.name));
                    let job = if kind == CatalogueKind::Plugins {
                        Job::InstallPlugin { entry: Box::new(e.clone()) }
                    } else {
                        Job::InstallTheme { entry: Box::new(e.clone()) }
                    };
                    app.tasks().run(job);
                }
                if ui.link("Repository").clicked() {
                    crate::platform::open_url(&format!("https://github.com/{}", e.repository));
                }
                if ui.link("Report this listing").clicked() {
                    crate::platform::open_url(&Market::report_url(kind, &e.id, &e.release.version));
                }
            });
        });
        if !e.permissions.is_empty() {
            widgets::card(ui, &col, |ui| {
                widgets::section(ui, &col, "Permissions it will ask for");
                for p in &e.permissions {
                    let text = Permission::parse(p).map(|x| x.describe()).unwrap_or("Unknown permission (install will be refused)");
                    ui.label(format!("•  {text}"));
                }
            });
        }
        if !e.dependencies.is_empty() {
            widgets::card(ui, &col, |ui| {
                widgets::section(ui, &col, "Requires");
                for d in &e.dependencies {
                    ui.label(format!("•  {d}"));
                }
            });
        }
        if !e.release.changelog.is_empty() || !e.install_notes.is_empty() {
            widgets::card(ui, &col, |ui| {
                if !e.install_notes.is_empty() {
                    widgets::section(ui, &col, "Installation notes");
                    ui.label(&e.install_notes);
                }
                if !e.release.changelog.is_empty() {
                    widgets::section(ui, &col, "Changelog");
                    ui.label(&e.release.changelog);
                }
            });
        }
        if !e.screenshots.is_empty() {
            widgets::card(ui, &col, |ui| {
                widgets::section(ui, &col, "Screenshots");
                ui.horizontal_wrapped(|ui| {
                    for url in e.screenshots.iter().take(6) {
                        match app.market.images.get(url) {
                            Some(Ok(tex)) => {
                                ui.add(egui::Image::new(tex).max_width(360.0).corner_radius(6));
                            }
                            Some(Err(err)) => {
                                ui.label(RichText::new(format!("(image unavailable: {err})")).color(col.muted));
                            }
                            None => {
                                // Loaded on demand, only when the detail page is opened.
                                app.market.images.insert(url.clone(), Err("loading…".into()));
                                app.tasks().run(Job::Image { url: url.clone() });
                            }
                        }
                    }
                });
            });
        }
    });
}

/// Results from the network worker.
pub fn on_done(app: &mut App, done: Done) {
    match done {
        Done::Catalogue { kind, result } => {
            let r = result.map_err(|e| e.to_string());
            if kind == CatalogueKind::Plugins {
                app.market.loading.remove("plugins");
                app.market.plugins = Some(r);
            } else {
                app.market.loading.remove("themes");
                app.market.themes = Some(r);
            }
        }
        Done::PluginPackage { entry, result } => {
            app.market.busy = None;
            match result {
                Err(e) => app.toast_err(format!("Download failed: {e}")),
                Ok(bytes) => match validate_plugin_package(&bytes, embersync_core::APP_VERSION) {
                    Err(e) => app.toast_err(format!("Package rejected: {e}")),
                    Ok(v) if v.manifest.id != entry.id || v.manifest.version != entry.release.version => {
                        app.toast_err("Package does not match its catalogue listing (id or version differ); not installed.")
                    }
                    Ok(v) => start_review(
                        app,
                        v,
                        InstallSource::Marketplace { catalogue: embersync_market::OFFICIAL_PLUGINS.into(), listing_status: entry.status.label().into() },
                        Some(entry.status),
                    ),
                },
            }
        }
        Done::ThemePackage { entry, result } => {
            app.market.busy = None;
            match result.and_then(|b| {
                embersync_theme::validate_package(&b, embersync_core::APP_VERSION).map_err(|e| e.to_string())
            }) {
                Err(e) => app.toast_err(format!("Theme not installed: {e}")),
                Ok((t, _)) if t.id != entry.id => {
                    app.toast_err("Theme does not match its listing; not installed.")
                }
                Ok((t, archive)) => install_theme(app, &t, &archive),
            }
        }
        Done::Image { url, result } => {
            let r = result.map(|img| app.ctx.load_texture(&url, img, egui::TextureOptions::LINEAR));
            app.market.images.insert(url, r);
        }
        Done::RamSetup(r) => crate::pages::integrations::ram_setup_downloaded(app, r),
        Done::SensorModules(r) => match r {
            Ok(()) => tracing::info!("sensor module ready"),
            Err(e) => tracing::warn!(error = %e, "could not fetch the sensor module"),
        },
    }
}

fn start_review(app: &mut App, v: ValidatedPlugin, source: InstallSource, listing: Option<ListingStatus>) {
    let root = plugins_root();
    let plan = install::plan(&root, &v, embersync_core::APP_VERSION);
    let missing = install::missing_dependencies(&root, &v.manifest, embersync_core::APP_VERSION);
    // Pre-select: previously granted permissions, plus non-sensitive ones requested.
    let prev: Vec<String> = app
        .state
        .as_ref()
        .and_then(|s| {
            s.plugins
                .iter()
                .find(|p| p.id == v.manifest.id)
                .map(|p| p.granted_permissions.clone())
        })
        .unwrap_or_default();
    let granted = v
        .manifest
        .requested_permissions()
        .into_iter()
        .filter(|p| prev.iter().any(|g| g == p.key()) || !p.sensitive())
        .map(|p| p.key().to_string())
        .collect();
    app.market.review = Some(Review {
        v,
        source,
        plan,
        missing,
        granted,
        listing,
    });
}

fn install_theme(app: &mut App, t: &embersync_theme::Theme, archive: &embersync_plugin::package::Archive) {
    match embersync_theme::install(&embersync_core::paths::themes_dir(), t, archive) {
        Ok(_) => {
            app.reload_themes();
            app.apply_theme(&t.id, true);
            app.toast(format!("Theme '{}' installed", t.name));
        }
        Err(e) => app.toast_err(format!("Theme not installed: {e}")),
    }
}

fn sideload_plugin(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("EmberSync plugin", &["emberplugin"])
        .pick_file()
    else {
        return;
    };
    let bytes = match std::fs::metadata(&path) {
        Ok(m) if m.len() > 20 * 1024 * 1024 => {
            return app.toast_err("That file is larger than the 20 MB plugin limit.");
        }
        _ => std::fs::read(&path),
    };
    match bytes
        .map_err(|e| e.to_string())
        .and_then(|b| validate_plugin_package(&b, embersync_core::APP_VERSION).map_err(|e| e.to_string()))
    {
        Err(e) => app.toast_err(format!("Package rejected: {e}")),
        Ok(v) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            start_review(app, v, InstallSource::Sideload { file_name: name }, None);
        }
    }
}

fn sideload_theme(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("EmberSync theme", &["embertheme", "json"])
        .pick_file()
    else {
        return;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return app.toast_err("Could not read the file.");
    };
    let res = if path.extension().is_some_and(|e| e == "json") {
        embersync_theme::validate_json(&bytes, embersync_core::APP_VERSION).map(|t| {
            let mut a = embersync_plugin::package::Archive::default();
            a.files.insert(embersync_theme::THEME_FILE.into(), bytes.clone());
            (t, a)
        })
    } else {
        embersync_theme::validate_package(&bytes, embersync_core::APP_VERSION)
    };
    match res {
        Ok((t, a)) => install_theme(app, &t, &a),
        Err(e) => app.toast_err(format!("Theme rejected: {e}")),
    }
}

/// Permission review dialog (shown over every page).
pub fn modals(app: &mut App, ctx: &egui::Context) {
    let Some(review) = app.market.review.as_mut() else {
        return;
    };
    let col = app.colors.clone();
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new("Review plugin")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let m = &review.v.manifest;
            ui.label(RichText::new(format!("{} {}", m.name, m.version)).size(18.0).strong());
            ui.label(RichText::new(format!("by {} · {}", m.author, m.id)).color(col.muted));
            ui.label(&m.description);
            match &review.plan {
                InstallPlan::Update { from } => {
                    ui.label(format!("Updates version {from}. Settings and stored data are kept."));
                }
                InstallPlan::Downgrade { from } => {
                    ui.label(RichText::new(format!("{}  This is OLDER than the installed {from}.", icon::WARNING)).color(col.warning));
                }
                InstallPlan::Reinstall => {
                    ui.label("Reinstalls the same version.");
                }
                InstallPlan::Fresh => {}
            }
            match (&review.source, review.listing) {
                (InstallSource::Sideload { file_name }, _) => {
                    ui.label(
                        RichText::new(format!("{}  Unverified: imported from '{file_name}'. Only install plugins from people you trust.", icon::WARNING))
                            .color(col.warning),
                    );
                }
                (_, Some(s)) => {
                    ui.label(RichText::new(format!("Marketplace listing: {}", s.label())).color(col.muted));
                }
                _ => {}
            }
            ui.separator();
            ui.label(RichText::new("Permissions").strong());
            ui.label(
                RichText::new("Plugins run in a sandbox: no files, network, other apps or raw device access. Untick anything you don't want to allow.")
                    .size(12.0)
                    .color(col.muted),
            );
            for p in m.requested_permissions() {
                let key = p.key().to_string();
                let mut on = review.granted.contains(&key);
                let label = RichText::new(p.describe()).color(if p.sensitive() { col.warning } else { col.text });
                if ui.checkbox(&mut on, label).changed() {
                    if on {
                        review.granted.insert(key);
                    } else {
                        review.granted.remove(&key);
                    }
                }
            }
            if !review.missing.is_empty() {
                ui.label(RichText::new(format!("Missing dependencies: {}", review.missing.join(", "))).color(col.danger));
            }
            if !review.granted.contains(Permission::RegisterEffects.key()) {
                ui.label(RichText::new("Without “Add lighting effects” the plugin installs but stays inactive.").size(12.0).color(col.muted));
            }
            ui.horizontal(|ui| {
                confirm = ui.add_enabled(review.missing.is_empty(), egui::Button::new(RichText::new("Install").strong())).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
    if cancel {
        app.market.review = None;
    } else if confirm {
        let review = app.market.review.take().expect("review present");
        let id = review.v.manifest.id.clone();
        match install::install(
            &plugins_root(),
            &review.v,
            review.source,
            embersync_core::APP_VERSION,
        ) {
            Ok(_) => {
                app.send(Request::SetPluginPermissions {
                    id: id.clone(),
                    granted: review.granted.into_iter().collect(),
                });
                app.send(Request::SetPluginEnabled {
                    id: id.clone(),
                    enabled: true,
                });
                app.refresh_effects();
                let first = review
                    .v
                    .manifest
                    .effects
                    .first()
                    .map(|e| format!("plugin:{}/{}", id, e.id));
                app.market.just_installed = Some((review.v.manifest.name.clone(), first));
            }
            Err(e) => app.toast_err(format!("Install failed: {e}")),
        }
    }
}

fn installed(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    egui::ScrollArea::vertical().id_salt("installed").show(ui, |ui| {
        widgets::section(ui, &col, "Plugins");
        if st.plugins.is_empty() {
            ui.label(RichText::new("No plugins installed.").color(col.muted));
        }
        for p in &st.plugins {
            widgets::card(ui, &col, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} {}", p.name, p.version))
                            .size(16.0)
                            .strong()
                            .color(col.text),
                    );
                    if p.loaded {
                        widgets::badge(ui, "Running", col.success);
                    } else if p.enabled {
                        widgets::badge(ui, "Not running", col.warning);
                    } else {
                        widgets::badge(ui, "Disabled", col.muted);
                    }
                });
                ui.label(
                    RichText::new(format!("{} · installed from: {}", p.id, p.source))
                        .size(12.0)
                        .color(col.muted),
                );
                if let Some(e) = &p.error {
                    ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).color(col.warning));
                }
                ui.horizontal(|ui| {
                    let mut en = p.enabled;
                    if ui.checkbox(&mut en, "Enabled").changed() {
                        app.send(Request::SetPluginEnabled {
                            id: p.id.clone(),
                            enabled: en,
                        });
                        app.refresh_effects();
                    }
                    if ui.button("Log").clicked()
                        && let Some(Response::Log { lines }) =
                            app.call(Request::GetPluginLog { id: p.id.clone() })
                    {
                        app.market.log_for = Some((p.id.clone(), lines));
                    }
                    if ui.button(format!("{}  Folder", icon::FOLDER_OPEN)).clicked() {
                        crate::platform::open_folder(&plugins_root().join(&p.id));
                    }
                    if ui.button(format!("{}  Uninstall", icon::TRASH)).clicked() {
                        let deps = install::dependents(&plugins_root(), &p.id, embersync_core::APP_VERSION);
                        if !deps.is_empty() {
                            app.toast_err(format!("Required by: {}", deps.join(", ")));
                        } else if let Err(e) = install::uninstall(&plugins_root(), &p.id, false) {
                            app.toast_err(e.to_string());
                        } else {
                            app.send(Request::SetPluginEnabled {
                                id: p.id.clone(),
                                enabled: false,
                            });
                            app.send(Request::ReloadPlugins);
                            app.refresh_effects();
                            app.toast(format!("{} removed (its saved data is kept)", p.name));
                        }
                    }
                });
                // Permission review/revoke.
                let mut granted: BTreeSet<String> = p.granted_permissions.iter().cloned().collect();
                let mut changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Permissions:").color(col.muted));
                    for req in &p.requested_permissions {
                        let mut on = granted.contains(req);
                        let label = Permission::parse(req).map(|x| x.describe()).unwrap_or(req);
                        if ui.checkbox(&mut on, label).changed() {
                            changed = true;
                            if on {
                                granted.insert(req.clone());
                            } else {
                                granted.remove(req);
                            }
                        }
                    }
                });
                if changed {
                    app.send(Request::SetPluginPermissions {
                        id: p.id.clone(),
                        granted: granted.into_iter().collect(),
                    });
                    app.refresh_effects();
                }
            });
            ui.add_space(6.0);
        }
        if let Some((id, lines)) = app.market.log_for.clone() {
            widgets::card(ui, &col, |ui| {
                ui.horizontal(|ui| {
                    widgets::section(ui, &col, &format!("Log: {id}"));
                    if ui.small_button(icon::X).clicked() {
                        app.market.log_for = None;
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .id_salt("plog")
                    .show(ui, |ui| {
                        for l in lines {
                            ui.label(RichText::new(l).monospace().size(12.0));
                        }
                    });
            });
        }
        ui.add_space(10.0);
        widgets::section(ui, &col, "Themes");
        let themes = app.themes.clone();
        for t in themes {
            widgets::card(ui, &col, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&t.theme.name).strong().color(col.text));
                    ui.label(
                        RichText::new(format!("v{} by {}", t.theme.version, t.theme.author))
                            .size(12.0)
                            .color(col.muted),
                    );
                    if t.dir.is_none() {
                        widgets::badge(ui, "Built-in", col.muted);
                    }
                    if app.ui_cfg.theme == t.theme.id {
                        widgets::badge(ui, "Active", col.success);
                    } else if ui.button("Apply").clicked() {
                        app.apply_theme(&t.theme.id, t.dir.is_some());
                    }
                    if ui.button("Export…").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.embertheme", t.theme.id))
                            .save_file()
                    {
                        match embersync_theme::export(&t.theme, t.dir.as_deref()) {
                            Ok(b) => {
                                let _ = std::fs::write(path, b);
                                app.toast("Theme exported");
                            }
                            Err(e) => app.toast_err(e.to_string()),
                        }
                    }
                    if t.dir.is_some() && ui.button(icon::TRASH).on_hover_text("Remove").clicked() {
                        if app.ui_cfg.theme == t.theme.id {
                            app.apply_theme(embersync_theme::DEFAULT_THEME, false);
                        }
                        let _ = embersync_theme::uninstall(&embersync_core::paths::themes_dir(), &t.theme.id);
                        app.reload_themes();
                    }
                });
            });
            ui.add_space(4.0);
        }
    });
}

fn updates(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    ensure_catalogue(app, CatalogueKind::Plugins, false);
    ensure_catalogue(app, CatalogueKind::Themes, false);
    ui.horizontal(|ui| {
        if ui.button(format!("{}  Check for updates", icon::ARROW_CLOCKWISE)).clicked() {
            ensure_catalogue(app, CatalogueKind::Plugins, true);
            ensure_catalogue(app, CatalogueKind::Themes, true);
        }
        ui.label(RichText::new("Updates are only checked when you open this page or press the button — never in the background.").size(12.0).color(col.muted));
    });
    let mut available: Vec<(CatalogueKind, Entry, String)> = Vec::new();
    let app_v = embersync_plugin::install::app_version_parse(embersync_core::APP_VERSION);
    if let Some(Ok((cat, _))) = &app.market.plugins {
        for p in install::list_installed(&plugins_root(), embersync_core::APP_VERSION, false)
            .into_iter()
            .flatten()
        {
            if let Some(e) = cat.entries.iter().find(|e| e.id == p.manifest.id) {
                let newer =
                    semver::Version::parse(&e.release.version).is_ok_and(|v| v > p.manifest.version());
                let compatible = semver::Version::parse(&e.min_embersync).is_ok_and(|v| v <= app_v);
                if newer && compatible {
                    available.push((CatalogueKind::Plugins, e.clone(), p.manifest.version.clone()));
                }
            }
        }
    }
    if let Some(Ok((cat, _))) = &app.market.themes {
        for t in app.themes.iter().filter(|t| t.dir.is_some()) {
            if let Some(e) = cat.entries.iter().find(|e| e.id == t.theme.id) {
                let newer = semver::Version::parse(&e.release.version).ok()
                    > semver::Version::parse(&t.theme.version).ok();
                if newer {
                    available.push((CatalogueKind::Themes, e.clone(), t.theme.version.clone()));
                }
            }
        }
    }
    ui.add_space(8.0);
    if available.is_empty() {
        ui.label(
            RichText::new("Everything is up to date (or the catalogue is unavailable).").color(col.muted),
        );
        return;
    }
    if ui.button(RichText::new("Update all").strong()).clicked() && app.market.busy.is_none() {
        for (kind, e, _) in &available {
            let job = if *kind == CatalogueKind::Plugins {
                Job::InstallPlugin {
                    entry: Box::new(e.clone()),
                }
            } else {
                Job::InstallTheme {
                    entry: Box::new(e.clone()),
                }
            };
            app.tasks().run(job);
        }
        app.market.busy = Some("Downloading updates…".into());
    }
    for (kind, e, from) in available {
        widgets::card(ui, &col, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&e.name).strong().color(col.text));
                ui.label(RichText::new(format!("{from} → {}", e.release.version)).color(col.accent));
                if ui.button("Update").clicked() && app.market.busy.is_none() {
                    app.market.busy = Some(format!("Downloading {}…", e.name));
                    let job = if kind == CatalogueKind::Plugins {
                        Job::InstallPlugin {
                            entry: Box::new(e.clone()),
                        }
                    } else {
                        Job::InstallTheme {
                            entry: Box::new(e.clone()),
                        }
                    };
                    app.tasks().run(job);
                }
            });
            if !e.release.changelog.is_empty() {
                ui.label(RichText::new(&e.release.changelog).size(12.0).color(col.muted));
            }
        });
    }
}

fn developer(app: &mut App, ui: &mut egui::Ui) {
    let col = app.colors.clone();
    let Some(st) = app.state.clone() else { return };
    egui::ScrollArea::vertical().id_salt("dev").show(ui, |ui| {
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Plugin development");
            let mut dev = st.developer_mode;
            if ui
                .checkbox(
                    &mut dev,
                    "Developer mode — load unpacked plugins from the dev folder",
                )
                .changed()
            {
                app.send(Request::SetDeveloperMode { enabled: dev });
            }
            ui.label(
                RichText::new(
                    "Unpacked plugins get the same sandbox and permission checks as installed ones.",
                )
                .size(12.0)
                .color(col.muted),
            );
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{}  Add plugin folder…", icon::FOLDER_OPEN))
                    .clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    match validate_plugin_dir(&dir, embersync_core::APP_VERSION) {
                        Err(e) => app.toast_err(format!("Not a valid plugin folder: {e}")),
                        Ok(v) => {
                            let dst = plugins_root().join("dev").join(&v.manifest.id);
                            let _ = std::fs::remove_dir_all(&dst);
                            let mut ok = true;
                            for (p, b) in &v.archive.files {
                                let f = dst.join(p);
                                ok &= f.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
                                    && std::fs::write(&f, b).is_ok();
                            }
                            if ok {
                                if !st.developer_mode {
                                    app.send(Request::SetDeveloperMode { enabled: true });
                                }
                                app.send(Request::ReloadPlugins);
                                app.toast(format!(
                                    "Copied '{}' to the dev folder — enable it under Installed",
                                    v.manifest.name
                                ));
                            } else {
                                app.toast_err("Could not copy the plugin files");
                            }
                        }
                    }
                }
                if ui
                    .button(format!("{}  Open dev folder", icon::FOLDER_OPEN))
                    .clicked()
                {
                    crate::platform::open_folder(&plugins_root().join("dev"));
                }
                if ui
                    .button(format!("{}  Reload plugins", icon::ARROWS_CLOCKWISE))
                    .clicked()
                {
                    app.send(Request::ReloadPlugins);
                    app.refresh_effects();
                }
            });
            ui.horizontal(|ui| {
                for (label, url) in [
                    (
                        "How to make plugins",
                        "https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/plugins/README.md",
                    ),
                    (
                        "How to make themes",
                        "https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/themes/README.md",
                    ),
                    (
                        "SDK reference",
                        "https://github.com/Domin-Studio/EmberSync/blob/main/docs/plugins/sdk.md",
                    ),
                    (
                        "Permissions",
                        "https://github.com/Domin-Studio/EmberSync/blob/main/docs/plugins/permissions.md",
                    ),
                    (
                        "Submit to the marketplace",
                        "https://github.com/Domin-Studio/EmberSync-Marketplace#publish-and-submit",
                    ),
                ] {
                    if ui.link(label).clicked() {
                        crate::platform::open_url(url);
                    }
                }
            });
        });
        ui.add_space(8.0);
        widgets::card(ui, &col, |ui| {
            widgets::section(ui, &col, "Theme editor");
            if app.market.editor.is_none() {
                if ui.button("Start from the current theme").clicked() {
                    let mut t = app.colors.raw.clone();
                    t.id = "my.theme".into();
                    t.name = "My theme".into();
                    t.author = "Me".into();
                    t.files.clear();
                    t.typography.font = None;
                    t.background.image = None;
                    t.preview = None;
                    app.market.editor = Some(t);
                }
                return;
            }
            let mut t = app.market.editor.clone().expect("editor");
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Name");
                changed |= ui.text_edit_singleline(&mut t.name).changed();
                ui.label("ID");
                changed |= ui.text_edit_singleline(&mut t.id).changed();
                ui.label("Author");
                changed |= ui.text_edit_singleline(&mut t.author).changed();
            });
            let p = &mut t.palette;
            egui::Grid::new("pal").num_columns(6).show(ui, |ui| {
                let mut i = 0;
                for (label, c) in [
                    ("Background", &mut p.background),
                    ("Surface", &mut p.surface),
                    ("Surface alt", &mut p.surface_alt),
                    ("Sidebar", &mut p.sidebar),
                    ("Text", &mut p.text),
                    ("Muted text", &mut p.text_muted),
                    ("Accent", &mut p.accent),
                    ("Accent 2", &mut p.accent_2),
                    ("Accent 3", &mut p.accent_3),
                    ("Border", &mut p.border),
                    ("Button", &mut p.button),
                    ("Button text", &mut p.button_text),
                ] {
                    ui.label(label);
                    changed |= widgets::color_button(ui, c);
                    i += 1;
                    if i % 3 == 0 {
                        ui.end_row();
                    }
                }
            });
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::Slider::new(&mut t.components.corner_radius, 0..=16).text("Corners"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut t.typography.scale, 0.8..=1.4).text("Text size"))
                    .changed();
                changed |= ui
                    .checkbox(&mut t.components.accent_gradient, "Accent gradients")
                    .changed();
            });
            let validation = t.validate(embersync_core::APP_VERSION);
            match &validation {
                Ok(()) => {
                    ui.label(
                        RichText::new(format!("{}  Valid and readable", icon::CHECK_CIRCLE))
                            .color(col.success),
                    );
                }
                Err(e) => {
                    ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).color(col.warning));
                }
            }
            if changed && validation.is_ok() {
                app.preview_theme(&t);
                app.market.previewing = true;
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(validation.is_ok(), egui::Button::new("Save & apply"))
                    .clicked()
                {
                    match embersync_theme::install_json(&embersync_core::paths::themes_dir(), &t) {
                        Ok(_) => {
                            app.reload_themes();
                            app.apply_theme(&t.id, false);
                            app.market.previewing = false;
                            app.toast("Theme saved");
                        }
                        Err(e) => app.toast_err(e.to_string()),
                    }
                }
                if ui
                    .add_enabled(validation.is_ok(), egui::Button::new("Export .embertheme…"))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{}.embertheme", t.id))
                        .save_file()
                {
                    match embersync_theme::export(&t, None) {
                        Ok(b) => {
                            let _ = std::fs::write(path, b);
                            app.toast("Theme exported");
                        }
                        Err(e) => app.toast_err(e.to_string()),
                    }
                }
                if ui.button("Close editor").clicked() {
                    app.market.editor = None;
                    if app.market.previewing {
                        app.end_preview();
                        app.market.previewing = false;
                    }
                    return;
                }
                if app.market.editor.is_some() {
                    app.market.editor = Some(t.clone());
                }
            });
        });
    });
}

/// Two large "spotlight" banners above the list (rotating daily through verified listings).
fn spotlight(app: &mut App, ui: &mut egui::Ui, kind: CatalogueKind, list: &[&Entry]) {
    let col = app.colors.clone();
    let mut picks: Vec<&&Entry> = list
        .iter()
        .filter(|e| e.featured || e.status == ListingStatus::Verified)
        .collect();
    if picks.len() < 2 {
        return;
    }
    let day = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        / 86_400) as usize;
    let n = picks.len();
    picks.rotate_left((day * 2) % n);
    let w = (ui.available_width() - 14.0) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (i, e) in picks.iter().take(2).enumerate() {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 150.0), egui::Sense::click());
            let p = ui.painter();
            let stops = if i == 0 {
                [col.accent, col.accent2, col.accent3]
            } else {
                [col.accent3, col.accent2, col.accent]
            };
            crate::kit::gradient_rect(p, rect, &stops);
            // Darken towards the text side so it stays readable on any theme.
            let mut mesh = egui::Mesh::default();
            let (a, b) = (col.bg.gamma_multiply(0.92), col.bg.gamma_multiply(0.35));
            mesh.colored_vertex(rect.left_top(), a);
            mesh.colored_vertex(rect.right_top(), b);
            mesh.colored_vertex(rect.right_bottom(), b);
            mesh.colored_vertex(rect.left_bottom(), a);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(mesh));
            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
            p.rect_stroke(
                rect,
                14,
                egui::Stroke::new(1.0 + hover, col.border.gamma_multiply(1.0 + hover)),
                egui::StrokeKind::Inside,
            );
            let x = rect.left() + 22.0;
            let chip = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 18.0), egui::vec2(86.0, 22.0));
            p.rect_filled(chip, 11.0, col.bg.gamma_multiply(0.8));
            p.text(
                chip.center(),
                egui::Align2::CENTER_CENTER,
                format!("{}  Spotlight", icon::STAR),
                crate::kit::semibold(11.0),
                col.warning,
            );
            p.text(
                egui::pos2(x, rect.top() + 62.0),
                egui::Align2::LEFT_CENTER,
                &e.name,
                crate::kit::bold(24.0),
                col.text,
            );
            let galley = p.layout(
                e.description.clone(),
                egui::FontId::proportional(12.5),
                col.text.gamma_multiply(0.85),
                w * 0.62,
            );
            p.galley(egui::pos2(x, rect.top() + 82.0), galley, col.text);
            let what = if kind == CatalogueKind::Plugins {
                "View effect"
            } else {
                "View theme"
            };
            let btn = egui::Rect::from_min_size(
                egui::pos2(rect.right() - 128.0, rect.bottom() - 46.0),
                egui::vec2(106.0, 30.0),
            );
            p.rect_filled(btn, 15.0, col.bg.gamma_multiply(0.85));
            p.rect_stroke(
                btn,
                15.0,
                egui::Stroke::new(1.0, col.text.gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
            p.text(
                btn.center(),
                egui::Align2::CENTER_CENTER,
                what,
                crate::kit::semibold(12.5),
                col.text,
            );
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.market.detail = Some((kind, e.id.clone()));
            }
        }
    });
    ui.add_space(14.0);
}

/// "X installed — try it now?" after a plugin install.
pub fn installed_prompt(app: &mut App, ctx: &egui::Context) {
    let Some((name, effect)) = app.market.just_installed.clone() else {
        return;
    };
    let col = app.colors.clone();
    let mut close = false;
    let frame = egui::Frame::new()
        .fill(col.surface)
        .stroke(egui::Stroke::new(1.0, col.border))
        .corner_radius(16.0)
        .inner_margin(24.0);
    egui::Modal::new(egui::Id::NULL.with("just-installed"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(crate::kit::h(format!("{name} installed"), 20.0, col.text));
            ui.label(RichText::new("It's ready on all your devices. Want to try it now?").color(col.muted));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if let Some(id) = &effect
                    && crate::kit::primary(ui, &col, &format!("{}  Use it now", icon::SPARKLE)).clicked()
                {
                    if let Some(st) = app.state.clone() {
                        let mut lighting = st.lighting;
                        lighting.base = embersync_core::effect::EffectSpec::new(id);
                        app.send(Request::SetLighting { lighting });
                    }
                    app.go(crate::app::Page::Effects);
                    close = true;
                }
                if crate::kit::ghost(ui, &col, "Later").clicked() {
                    close = true;
                }
            });
        });
    if close {
        app.market.just_installed = None;
    }
}
