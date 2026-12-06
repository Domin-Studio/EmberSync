//! EmberSync marketplace client. GitHub is the only host: catalogues are JSON files in public
//! GitHub repositories, packages are GitHub Release assets.
//!
//! Network rules:
//! - Only `https://` to an allow-list of GitHub hosts, checked on every request **and every
//!   redirect** (redirects are followed manually).
//! - Nothing runs in the background: requests happen only when the user opens/refreshes the
//!   marketplace or presses "Check for updates".
//! - Responses are cached on disk with their ETag; revalidation uses `If-None-Match`, and a `304`
//!   does not count against GitHub's API rate limit.
//! - Rate limits (`403`/`429` + `x-ratelimit-*`) are respected; until reset, cached data is served.
//! - Transient failures retry with exponential backoff + jitter.
//! - Downloads are size-capped and must match a SHA-256 published by the catalogue (or by GitHub's
//!   asset digest for unreviewed upstream releases). No token is ever embedded or sent.

pub mod catalogue;
pub mod http;

pub use catalogue::*;
pub use http::{Http, HttpResponse, UreqHttp};

use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const OFFICIAL_PLUGINS: &str =
    "https://raw.githubusercontent.com/Domin-Studio/EmberSync-Marketplace/main/plugins/catalogue.json";
pub const OFFICIAL_THEMES: &str =
    "https://raw.githubusercontent.com/Domin-Studio/EmberSync-Marketplace/main/themes/catalogue.json";
pub const REPORT_PLUGIN_URL: &str = "https://github.com/Domin-Studio/EmberSync-Marketplace/issues/new";
pub const REPORT_THEME_URL: &str = "https://github.com/Domin-Studio/EmberSync-Marketplace/issues/new";

pub const ALLOWED_HOSTS: [&str; 6] = [
    "github.com",
    "api.github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "avatars.githubusercontent.com",
];

const CATALOGUE_TTL: Duration = Duration::from_secs(15 * 60);
pub const MAX_CATALOGUE: usize = 4 * 1024 * 1024;
pub const MAX_PACKAGE: usize = 20 * 1024 * 1024;
pub const MAX_IMAGE: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum MarketError {
    #[error("blocked URL (only https GitHub hosts are allowed): {0}")]
    Blocked(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("GitHub returned HTTP {0}")]
    Status(u16),
    #[error("GitHub rate limit reached; try again after {0} (cached data shown)")]
    RateLimited(String),
    #[error("not published yet (HTTP 404): {0}")]
    NotFound(String),
    #[error("invalid catalogue: {0}")]
    Invalid(String),
    #[error("download is larger than allowed ({0} bytes)")]
    TooLarge(usize),
    #[error("checksum mismatch: the downloaded file is not the file the listing refers to")]
    Checksum,
    #[error("no verifiable checksum for this release; refusing to install it")]
    NoChecksum,
}

/// Validate that a URL is https to an allowed GitHub host. Returns the host.
pub fn check_url(url: &str) -> Result<&str, MarketError> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| MarketError::Blocked(url.into()))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.contains(':') || !ALLOWED_HOSTS.contains(&host) {
        return Err(MarketError::Blocked(url.into()));
    }
    if url.len() > 2048 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(MarketError::Blocked(url.into()));
    }
    Ok(host)
}

/// `owner/repo` with GitHub's allowed characters only.
pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && s != "."
            && s != ".."
    };
    matches!((parts.next(), parts.next(), parts.next()), (Some(o), Some(r), None) if ok(o) && ok(r))
}

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CacheEntry {
    url: String,
    etag: Option<String>,
    fetched_at: u64,
    #[serde(default)]
    body_file: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FetchInfo {
    pub from_cache: bool,
    pub revalidated: bool,
    /// Set if GitHub refused us and we fell back to cached data.
    pub warning: Option<String>,
}

pub struct Market {
    http: Box<dyn Http>,
    cache_dir: PathBuf,
    rate_limited_until: std::sync::Mutex<Option<u64>>,
}

impl Market {
    pub fn new(http: Box<dyn Http>, cache_dir: PathBuf) -> Self {
        Self {
            http,
            cache_dir,
            rate_limited_until: std::sync::Mutex::new(None),
        }
    }

    pub fn with_default_http() -> Self {
        Self::new(
            Box::new(UreqHttp::new()),
            embersync_core::paths::cache_dir().join("market"),
        )
    }

    fn cache_paths(&self, url: &str) -> (PathBuf, PathBuf) {
        let key = &sha256_hex(url.as_bytes())[..24];
        (
            self.cache_dir.join(format!("{key}.json")),
            self.cache_dir.join(format!("{key}.body")),
        )
    }

    fn read_cache(&self, url: &str) -> Option<(CacheEntry, Vec<u8>)> {
        let (meta, body) = self.cache_paths(url);
        let e: CacheEntry = serde_json::from_slice(&std::fs::read(meta).ok()?).ok()?;
        (e.url == url).then_some(())?;
        Some((e, std::fs::read(body).ok()?))
    }

    fn write_cache(&self, url: &str, etag: Option<String>, body: &[u8]) {
        let (meta, bpath) = self.cache_paths(url);
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let e = CacheEntry {
            url: url.into(),
            etag,
            fetched_at: now_secs(),
            body_file: bpath.display().to_string(),
        };
        if std::fs::write(&bpath, body).is_ok() {
            let _ = std::fs::write(meta, serde_json::to_vec(&e).unwrap_or_default());
        }
    }

    /// GET with allow-list, manual redirects, retries/backoff and rate-limit awareness.
    fn get_raw(&self, url: &str, etag: Option<&str>, limit: usize) -> Result<HttpResponse, MarketError> {
        if let Some(until) = *self.rate_limited_until.lock().unwrap()
            && now_secs() < until
            && url.contains("api.github.com")
        {
            return Err(MarketError::RateLimited(format!("{} s", until - now_secs())));
        }
        let mut current = url.to_string();
        for _hop in 0..5 {
            check_url(&current)?;
            let mut headers = vec![
                (
                    "Accept",
                    "application/vnd.github+json, application/json, */*".to_string(),
                ),
                ("X-GitHub-Api-Version", "2022-11-28".to_string()),
                ("User-Agent", format!("EmberSync/{}", embersync_core::APP_VERSION)),
            ];
            if let (Some(t), true) = (etag, current == url) {
                headers.push(("If-None-Match", t.to_string()));
            }
            let mut attempt = 0;
            let resp = loop {
                match self.http.get(&current, &headers, limit) {
                    Ok(r) if r.status >= 500 && attempt < 3 => {}
                    Ok(r) => break r,
                    Err(e) if attempt >= 3 => return Err(MarketError::Network(e)),
                    Err(_) => {}
                }
                attempt += 1;
                // Exponential backoff with jitter: ~0.5 s, 1 s, 2 s.
                let jitter = (now_secs() % 7) * 30;
                std::thread::sleep(
                    self.http.backoff_base() * (1 << (attempt - 1)) + Duration::from_millis(jitter),
                );
            };
            match resp.status {
                301 | 302 | 303 | 307 | 308 => {
                    let loc = resp.header("location").ok_or(MarketError::Status(resp.status))?;
                    current = loc.to_string();
                    continue;
                }
                403 | 429 if resp.header("x-ratelimit-remaining") == Some("0") || resp.status == 429 => {
                    let reset = resp
                        .header("x-ratelimit-reset")
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(now_secs() + 60);
                    *self.rate_limited_until.lock().unwrap() = Some(reset);
                    return Err(MarketError::RateLimited(format!(
                        "{} s",
                        reset.saturating_sub(now_secs())
                    )));
                }
                404 => return Err(MarketError::NotFound(current)),
                _ => return Ok(resp),
            }
        }
        Err(MarketError::Network("too many redirects".into()))
    }

    /// Cached GET for JSON-ish resources (catalogues, release metadata, images).
    pub fn get_cached(
        &self,
        url: &str,
        force: bool,
        limit: usize,
    ) -> Result<(Vec<u8>, FetchInfo), MarketError> {
        let cached = self.read_cache(url);
        if let Some((e, body)) = &cached
            && !force
            && now_secs().saturating_sub(e.fetched_at) < CATALOGUE_TTL.as_secs()
        {
            return Ok((
                body.clone(),
                FetchInfo {
                    from_cache: true,
                    ..Default::default()
                },
            ));
        }
        let etag = cached.as_ref().and_then(|(e, _)| e.etag.clone());
        match self.get_raw(url, etag.as_deref(), limit) {
            Ok(r) if r.status == 304 => {
                let (_, body) = cached.ok_or(MarketError::Status(304))?;
                self.write_cache(url, etag, &body);
                Ok((
                    body,
                    FetchInfo {
                        from_cache: true,
                        revalidated: true,
                        warning: None,
                    },
                ))
            }
            Ok(r) if r.status == 200 => {
                if r.body.len() > limit {
                    return Err(MarketError::TooLarge(r.body.len()));
                }
                self.write_cache(url, r.header("etag").map(str::to_string), &r.body);
                Ok((r.body, FetchInfo::default()))
            }
            Ok(r) => Err(MarketError::Status(r.status)),
            Err(e @ (MarketError::RateLimited(_) | MarketError::Network(_))) => match cached {
                Some((_, body)) => Ok((
                    body,
                    FetchInfo {
                        from_cache: true,
                        revalidated: false,
                        warning: Some(e.to_string()),
                    },
                )),
                None => Err(e),
            },
            Err(e) => Err(e),
        }
    }

    pub fn fetch_catalogue(&self, url: &str, force: bool) -> Result<(Catalogue, FetchInfo), MarketError> {
        let (body, info) = self.get_cached(url, force, MAX_CATALOGUE)?;
        let c = Catalogue::parse(&body)?;
        Ok((c, info))
    }

    /// Download a release asset and verify it against `sha256` before returning any bytes.
    pub fn download_verified(&self, url: &str, sha256: &str, max: usize) -> Result<Vec<u8>, MarketError> {
        if sha256.len() != 64 {
            return Err(MarketError::NoChecksum);
        }
        let r = self.get_raw(url, None, max)?;
        if r.status != 200 {
            return Err(MarketError::Status(r.status));
        }
        if r.body.len() > max {
            return Err(MarketError::TooLarge(r.body.len()));
        }
        if !sha256_hex(&r.body).eq_ignore_ascii_case(sha256) {
            return Err(MarketError::Checksum);
        }
        Ok(r.body)
    }

    /// Download the package a catalogue entry points at.
    pub fn download_entry(&self, entry: &Entry) -> Result<Vec<u8>, MarketError> {
        let rel = &entry.release;
        self.download_verified(
            &rel.download_url(&entry.repository),
            &rel.sha256,
            (rel.size as usize).clamp(1, MAX_PACKAGE),
        )
    }

    /// Latest upstream GitHub release (may be newer than what the catalogue has reviewed).
    pub fn latest_upstream(
        &self,
        repo: &str,
        asset_suffix: &str,
        force: bool,
    ) -> Result<Option<UpstreamRelease>, MarketError> {
        if !valid_repo(repo) {
            return Err(MarketError::Invalid(format!("bad repository '{repo}'")));
        }
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let (body, _) = match self.get_cached(&url, force, 1024 * 1024) {
            Err(MarketError::NotFound(_)) => return Ok(None),
            r => r?,
        };
        UpstreamRelease::from_github_json(&body, asset_suffix)
    }

    /// Fetch a preview image on demand (cached, size-limited, GitHub hosts only).
    pub fn image(&self, url: &str) -> Result<Vec<u8>, MarketError> {
        Ok(self.get_cached(url, false, MAX_IMAGE)?.0)
    }

    pub fn report_url(kind: CatalogueKind, id: &str, version: &str) -> String {
        let base = if kind == CatalogueKind::Themes {
            REPORT_THEME_URL
        } else {
            REPORT_PLUGIN_URL
        };
        let enc = |s: &str| -> String {
            s.bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect()
        };
        let label = if kind == CatalogueKind::Themes {
            "theme"
        } else {
            "plugin"
        };
        format!(
            "{base}?labels=report,{label}&title={}",
            enc(&format!("Report: {id} {version}"))
        )
    }
}

#[cfg(test)]
mod tests;
