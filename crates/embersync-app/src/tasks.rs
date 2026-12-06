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
