//! USB device discovery. Event-driven: the service calls [`Discovery::scan`] at startup and when
//! Windows reports a device arrival/removal — there is no periodic polling.

use crate::driver::Driver;
use embersync_core::device::DeviceId;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub type ZoneSizes<'a> = &'a dyn Fn(&DeviceId, &str) -> Option<u16>;

#[derive(Default)]
pub struct ScanResult {
    pub opened: Vec<Box<dyn Driver>>,
    /// Hardware keys of every allow-listed collection currently present (for removal detection).
    pub present_keys: HashSet<String>,
    pub errors: Vec<String>,
}

pub struct Discovery {
    #[cfg(feature = "hid")]
    api: Option<hidapi::HidApi>,
    /// Keys that failed to open/probe recently, with the time of failure (retry after back-off).
    failed: HashMap<String, Instant>,
}

const RETRY_AFTER: Duration = Duration::from_secs(20);

impl Default for Discovery {
    fn default() -> Self {
        Self::new()
    }
}

impl Discovery {
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "hid")]
            api: None,
            failed: HashMap::new(),
        }
    }

    /// Forget failure back-off (user pressed "Rescan").
    pub fn reset_backoff(&mut self) {
        self.failed.clear();
    }

    #[cfg(not(feature = "hid"))]
    pub fn scan(&mut self, _open: &HashSet<String>, _sizes: ZoneSizes<'_>) -> ScanResult {
        ScanResult::default()
    }

    #[cfg(feature = "hid")]
    pub fn scan(&mut self, open: &HashSet<String>, sizes: ZoneSizes<'_>) -> ScanResult {
        use crate::drivers::*;
        use crate::registry::{self, Protocol};
        use crate::transport::HidTransport;

        let mut res = ScanResult::default();
        let api = match &mut self.api {
            Some(api) => {
                if let Err(e) = api.refresh_devices() {
                    res.errors.push(format!("HID refresh failed: {e}"));
                }
                api
            }
            None => match hidapi::HidApi::new() {
                Ok(a) => self.api.insert(a),
                Err(e) => {
                    res.errors.push(format!("HID unavailable: {e}"));
                    return res;
                }
            },
        };

        // Group allow-listed collections per (vid, pid, serial).
        let mut groups: HashMap<(u16, u16, String), Vec<hidapi::DeviceInfo>> = HashMap::new();
        for d in api.device_list() {
            let Some(k) = registry::lookup(d.vendor_id(), d.product_id()) else {
                continue;
            };
            if k.interface.is_some_and(|i| i != d.interface_number()) {
                continue;
            }
            if k.usage_page.is_some_and(|u| u != d.usage_page()) {
                continue;
            }
            let serial = d.serial_number().unwrap_or("").to_string();
            groups
                .entry((d.vendor_id(), d.product_id(), serial))
                .or_default()
                .push(d.clone());
        }

        let now = Instant::now();
        self.failed.retain(|_, t| now.duration_since(*t) < RETRY_AFTER);

        for ((vid, pid, _serial), mut cands) in groups {
            let known = registry::lookup(vid, pid).expect("grouped from registry");
            // Deterministic order: lowest interface / collection path first.
            cands.sort_by(|a, b| a.path().cmp(b.path()));
            let keys: Vec<String> = cands
                .iter()
                .map(|c| c.path().to_string_lossy().into_owned())
                .collect();
            res.present_keys.extend(keys.iter().cloned());
            if keys.iter().any(|k| open.contains(k)) || keys.iter().all(|k| self.failed.contains_key(k)) {
                continue;
            }
            let mut last_err = None;
            for (cand, key) in cands.iter().zip(&keys) {
                let dev = match cand.open_device(api) {
                    Ok(d) => d,
                    Err(e) => {
                        last_err = Some(format!("open failed: {e}"));
                        continue;
                    }
                };
                let t = HidTransport::new(dev);
                let key = key.clone();
                let opened: Result<Box<dyn Driver>, crate::HwError> = match known.protocol {
                    Protocol::AuraUsbMainboard => {
                        aura_usb::AuraUsb::open(t, key.clone(), vid, pid, known.support, sizes)
                            .map(|d| Box::new(d) as _)
                    }
                    Protocol::RazerExtended {
                        transaction_id,
                        led_id,
                        rows,
                        cols,
                    } => razer::Razer::open(
                        t,
                        key.clone(),
                        vid,
                        pid,
                        known.name,
                        known.kind,
                        known.support,
                        transaction_id,
                        led_id,
                        rows,
                        cols,
                    )
                    .map(|d| Box::new(d) as _),
                    Protocol::SteelSeriesAerox5 { wireless } => Ok(Box::new(aerox5::Aerox5::open(
                        t,
                        key.clone(),
                        vid,
                        pid,
                        known.name,
                        known.support,
                        wireless,
                    )) as _),
                    Protocol::ArctisProWireless => Ok(Box::new(arctis_pro_wireless::ArctisProWireless::open(
                        t,
                        key.clone(),
                        vid,
                        pid,
                        known.support,
                    )) as _),
                    Protocol::HyperXQuadcastS => {
                        Ok(Box::new(quadcast::QuadcastS::open(t, key.clone(), vid, pid, known.support)) as _)
                    }
                };
                match opened {
                    Ok(d) => {
                        tracing::info!(device = %d.info().name, %key, "device opened");
                        res.opened.push(d);
                        last_err = None;
                        break;
                    }
                    Err(e) => last_err = Some(format!("probe failed: {e}")),
                }
            }
            if let Some(e) = last_err {
                for k in &keys {
                    self.failed.insert(k.clone(), now);
                }
                res.errors
                    .push(format!("{} {:04x}:{:04x}: {e}", known.name, vid, pid));
            }
        }
        res
    }
}
