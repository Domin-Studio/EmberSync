//! EmberSync desktop UI. A thin client of the service: closing this window frees all of its memory
//! while the service keeps your lighting running.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod kit;
mod pages;
mod platform;
mod preview;
mod style;
mod tasks;
mod widgets;

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--reset-theme") {
        style::UiConfig::reset_theme();
    }
    if !platform::acquire_single_instance() {
        platform::focus_existing_window();
        return Ok(());
    }
    platform::ensure_service_running();

    let icon = {
        let size = 64;
        eframe::egui::IconData {
            rgba: embersync_core::brand::icon_rgba(size),
            width: size,
            height: size,
        }
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("EmberSync")
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "EmberSync",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
