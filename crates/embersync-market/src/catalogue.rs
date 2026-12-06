//! Catalogue schema (`catalogue/plugins.json`, `catalogue/themes.json`). Entries point at
//! independent GitHub repositories; the catalogue pins the reviewed release and its SHA-256.

use crate::MarketError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogueKind {
    Plugins,
    Themes,
}

/// Listing status. Never implies a security audit — see `docs/marketplace/submission-guide.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListingStatus {
    /// Maintained by Domin Studio.
    Verified,
    /// Third party; the listed release was reviewed when it was added to the catalogue.
    Community,
    /// Listed but not reviewed.
    Unverified,
}

impl ListingStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "Verified (Domin Studio)",
            Self::Community => "Community",
            Self::Unverified => "Unverified",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub tag: String,
    /// Asset file name in the GitHub release.
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub published: String,
    #[serde(default)]
    pub changelog: String,
}

impl Release {
    pub fn download_url(&self, repo: &str) -> String {
        format!(
            "https://github.com/{repo}/releases/download/{}/{}",
            self.tag, self.asset
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    /// `owner/repo` on GitHub.
    pub repository: String,
    pub status: ListingStatus,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub screenshots: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    pub min_embersync: String,
    pub release: Release,
    #[serde(default)]
    pub install_notes: String,
    /// GitHub stars at catalogue generation time — the only "popularity" signal we show, and only
    /// when present (GitHub does not expose download counts for unauthenticated listing).
    #[serde(default)]
    pub stars: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalogue {
    pub schema: u32,
    pub kind: CatalogueKind,
    #[serde(default)]
    pub generated: String,
    pub entries: Vec<Entry>,
}

impl Catalogue {
    pub fn parse(bytes: &[u8]) -> Result<Self, MarketError> {
        let c: Catalogue = serde_json::from_slice(bytes).map_err(|e| MarketError::Invalid(e.to_string()))?;
        if c.schema != 1 {
            return Err(MarketError::Invalid(format!("unsupported schema {}", c.schema)));
        }
        Ok(c.sanitized())
    }

    /// Drop entries that are malformed instead of failing the whole catalogue.
    fn sanitized(mut self) -> Self {
        self.entries.retain(|e| {
            crate::valid_repo(&e.repository)
                && e.release.sha256.len() == 64
                && e.release.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                && semver::Version::parse(&e.release.version).is_ok()
                && semver::Version::parse(&e.min_embersync).is_ok()
                && !e.release.asset.contains(['/', '\\'])
                && !e.release.tag.contains(['/', '\\', '?', '#'])
                && e.screenshots.iter().all(|s| crate::check_url(s).is_ok())
                && e.name.chars().count() <= 48
        });
        let mut seen = std::collections::HashSet::new();
        self.entries.retain(|e| seen.insert(e.id.clone()));
        self
    }

    /// Search by name/author/description/tags, filtered by category.
    pub fn search(&self, query: &str, category: Option<&str>) -> Vec<&Entry> {
        let q = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|e| category.is_none_or(|c| e.category.eq_ignore_ascii_case(c)))
            .filter(|e| {
                q.is_empty()
                    || e.name.to_lowercase().contains(&q)
                    || e.author.to_lowercase().contains(&q)
                    || e.description.to_lowercase().contains(&q)
                    || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn categories(&self) -> Vec<String> {
        let mut c: Vec<String> = self
            .entries
            .iter()
            .map(|e| e.category.clone())
            .filter(|c| !c.is_empty())
            .collect();
        c.sort();
        c.dedup();
        c
    }
}

/// A newer release found directly on GitHub (not yet reviewed by the catalogue).
#[derive(Debug, Clone, PartialEq)]
pub struct UpstreamRelease {
    pub tag: String,
    pub version: String,
    pub asset_url: String,
    pub size: u64,
    /// From GitHub's `digest` field (`sha256:…`), if GitHub provided one.
    pub sha256: Option<String>,
    pub body: String,
}

impl UpstreamRelease {
    pub fn from_github_json(bytes: &[u8], asset_suffix: &str) -> Result<Option<Self>, MarketError> {
        let v: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| MarketError::Invalid(e.to_string()))?;
        let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
        if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
            return Ok(None);
        }
        let Some(asset) = v["assets"].as_array().and_then(|a| {
            a.iter()
                .find(|x| x["name"].as_str().is_some_and(|n| n.ends_with(asset_suffix)))
        }) else {
            return Ok(None);
        };
        let sha256 = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .map(str::to_string);
        Ok(Some(Self {
            version: tag.trim_start_matches('v').to_string(),
            tag,
            asset_url: asset["browser_download_url"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            size: asset["size"].as_u64().unwrap_or(0),
            sha256,
            body: v["body"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(4000)
                .collect(),
        }))
    }
}
