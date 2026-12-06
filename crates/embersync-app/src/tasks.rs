//! Background jobs (network, package validation) so the UI thread never blocks on GitHub.

use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Job {
    Catalogue {
        kind: embersync_market::CatalogueKind,
        force: bool,
    },
    InstallPlugin {
        entry: Box<embersync_market::Entry>,
    },
    InstallTheme {
        entry: Box<embersync_market::Entry>,
    },
    Image {
        url: String,
    },
    RamSetup,
    /// Fetch the verified PawnIO modules only (existing setups gaining sensor support; no admin).
    SensorModules,
}

pub enum Done {
    Catalogue {
        kind: embersync_market::CatalogueKind,
        result:
            Result<(embersync_market::Catalogue, embersync_market::FetchInfo), embersync_market::MarketError>,
    },
    /// Downloaded and checksum-verified package bytes, ready for local validation + review.
    PluginPackage {
        entry: Box<embersync_market::Entry>,
        result: Result<Vec<u8>, String>,
    },
    ThemePackage {
        entry: Box<embersync_market::Entry>,
        result: Result<Vec<u8>, String>,
    },
    Image {
        url: String,
        result: Result<eframe::egui::ColorImage, String>,
    },
    /// Downloads verified, then the one-time setup was launched: `true` if the user approved the
    /// Windows prompt. Runs on the task thread so the UI never freezes behind the prompt.
    RamSetup(Result<bool, String>),
    SensorModules(Result<(), String>),
}

pub struct Tasks {
    tx: Sender<Job>,
    pub rx: Receiver<Done>,
}

impl Tasks {
    /// One worker thread, created lazily on first use and blocked when idle.
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (jtx, jrx) = channel::<Job>();
        let (dtx, drx) = channel::<Done>();
        let _ = std::thread::Builder::new().name("ui-net".into()).spawn(move || {
            let market = embersync_market::Market::with_default_http();
            for job in jrx {
                let done = match job {
                    Job::Catalogue { kind, force } => {
                        let url = match kind {
                            embersync_market::CatalogueKind::Plugins => embersync_market::OFFICIAL_PLUGINS,
                            embersync_market::CatalogueKind::Themes => embersync_market::OFFICIAL_THEMES,
                        };
                        Done::Catalogue {
                            kind,
                            result: market.fetch_catalogue(url, force),
                        }
                    }
                    Job::InstallPlugin { entry } => {
                        let result = market.download_entry(&entry).map_err(|e| e.to_string());
                        Done::PluginPackage { entry, result }
                    }
                    Job::InstallTheme { entry } => {
                        let result = market.download_entry(&entry).map_err(|e| e.to_string());
                        Done::ThemePackage { entry, result }
                    }
                    Job::RamSetup => Done::RamSetup(
                        fetch_pawnio_module(&market)
                            .and_then(|_| fetch_pawnio_installer(&market))
                            .map(|installer| crate::platform::start_smbus_setup(&installer)),
                    ),
                    Job::SensorModules => Done::SensorModules(fetch_pawnio_module(&market)),
                    Job::Image { url } => {
                        let result = market
                            .image(&url)
                            .map_err(|e| e.to_string())
                            .and_then(|b| decode(&b));
                        Done::Image { url, result }
                    }
                };
                if dtx.send(done).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { tx: jtx, rx: drx }
    }

    pub fn run(&self, job: Job) {
        let _ = self.tx.send(job);
    }
}

/// Decode a PNG/JPEG with a hard pixel cap (decompression-bomb protection).
pub fn decode(bytes: &[u8]) -> Result<eframe::egui::ColorImage, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if (w as u64) * (h as u64) > 8_000_000 {
        return Err("image too large".into());
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .thumbnail(1280, 720)
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(eframe::egui::ColorImage::from_rgba_unmultiplied(
        size,
        img.as_raw(),
    ))
}

/// Download the official signed PawnIO module release from GitHub, verify the archive's SHA-256,
/// and store only the SMBus module the RAM helper needs.
fn fetch_pawnio_module(market: &embersync_market::Market) -> Result<(), String> {
    use embersync_hw::pawnio::{LPC_MODULE, MODULES_RELEASE, MODULES_ZIP_SHA256, SMBUS_MODULE};
    let zip = market
        .download_verified(MODULES_RELEASE, MODULES_ZIP_SHA256, 2 * 1024 * 1024)
        .map_err(|e| e.to_string())?;
    let dir = embersync_core::paths::data_dir().join("pawnio");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // SMBus for RAM lighting; LpcIO for read-only fan/temperature monitoring.
    for name in [SMBUS_MODULE, LPC_MODULE] {
        let module =
            embersync_plugin::package::extract_one(&zip, name, 1024 * 1024).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(name), module).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Download the official signed PawnIO installer (checksum-pinned). It is only ever *run* by the
/// elevated helper, which verifies the checksum again on its own copy.
fn fetch_pawnio_installer(market: &embersync_market::Market) -> Result<std::path::PathBuf, String> {
    use embersync_hw::pawnio::{INSTALLER_SHA256, INSTALLER_URL};
    let dir = embersync_core::paths::data_dir().join("pawnio");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("PawnIO_setup.exe");
    if embersync_hw::pawnio::status() != embersync_hw::pawnio::PawnIoStatus::NotInstalled {
        return Ok(path); // already installed: the helper skips the installer
    }
    let bytes = market
        .download_verified(INSTALLER_URL, INSTALLER_SHA256, 8 * 1024 * 1024)
        .map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}
