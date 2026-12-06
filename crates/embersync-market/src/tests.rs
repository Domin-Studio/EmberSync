use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct MockHttp {
    script: Arc<Mutex<VecDeque<(String, HttpResponse)>>>,
    seen: Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>,
}

impl MockHttp {
    fn push(&self, url_prefix: &str, status: u16, headers: &[(&str, &str)], body: &[u8]) {
        self.script.lock().unwrap().push_back((
            url_prefix.into(),
            HttpResponse {
                status,
                headers: headers
                    .iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
                body: body.to_vec(),
            },
        ));
    }
    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl Http for MockHttp {
    fn get(&self, url: &str, headers: &[(&str, String)], _limit: usize) -> Result<HttpResponse, String> {
        self.seen.lock().unwrap().push((
            url.into(),
            headers.iter().map(|(a, b)| (a.to_string(), b.clone())).collect(),
        ));
        let (prefix, resp) = self.script.lock().unwrap().pop_front().ok_or("network down")?;
        assert!(
            url.starts_with(&prefix),
            "unexpected request {url}, expected {prefix}"
        );
        Ok(resp)
    }
    fn backoff_base(&self) -> Duration {
        Duration::from_millis(1)
    }
}

fn market(http: &MockHttp) -> (tempfile::TempDir, Market) {
    let d = tempfile::tempdir().unwrap();
    let m = Market::new(Box::new(http.clone()), d.path().to_path_buf());
    (d, m)
}

fn catalogue_json(sha: &str) -> Vec<u8> {
    serde_json::json!({
        "schema": 1, "kind": "plugins", "generated": "2026-12-06",
        "entries": [
            {"id": "io.github.alice.aurora", "name": "Aurora", "author": "Alice", "description": "Northern lights",
             "category": "Ambient", "repository": "alice/aurora", "status": "community", "featured": true,
             "tags": ["calm"], "permissions": ["effects.register"], "min_embersync": "0.1.0",
             "release": {"version": "1.2.0", "tag": "v1.2.0", "asset": "aurora.emberplugin", "sha256": sha, "size": 5}},
            {"id": "bad", "name": "Bad", "author": "x", "description": "", "repository": "../../etc",
             "status": "unverified", "min_embersync": "0.1.0",
             "release": {"version": "1.0.0", "tag": "v1", "asset": "x", "sha256": sha, "size": 1}},
            {"id": "evil.screens", "name": "Evil", "author": "x", "description": "", "repository": "x/y",
             "status": "unverified", "min_embersync": "0.1.0", "screenshots": ["https://evil.example/track.png"],
             "release": {"version": "1.0.0", "tag": "v1", "asset": "x", "sha256": sha, "size": 1}}
        ]
    })
    .to_string()
    .into_bytes()
}

#[test]
fn url_allow_list() {
    assert!(check_url("https://raw.githubusercontent.com/a/b/main/x.json").is_ok());
    assert!(check_url("https://github.com/a/b/releases/download/v1/x").is_ok());
    for bad in [
        "http://github.com/x",
        "https://evil.com/x",
        "https://github.com.evil.com/x",
        "https://user@github.com/x",
        "https://github.com:8443/x",
        "file:///c:/x",
        "https://github.com/a b",
    ] {
        assert!(check_url(bad).is_err(), "{bad}");
    }
    assert!(valid_repo("Domin-Studio/EmberSync"));
    assert!(!valid_repo("a/b/c"));
    assert!(!valid_repo("../x"));
}

#[test]
fn catalogue_is_sanitised_and_searchable() {
    let c = Catalogue::parse(&catalogue_json(&"a".repeat(64))).unwrap();
    assert_eq!(c.entries.len(), 1, "malformed / tracking entries dropped");
    assert_eq!(c.search("ali", None).len(), 1);
    assert_eq!(c.search("calm", Some("ambient")).len(), 1);
    assert_eq!(c.search("", Some("Audio")).len(), 0);
    assert_eq!(c.categories(), vec!["Ambient".to_string()]);
    assert!(Catalogue::parse(b"{\"schema\":2,\"kind\":\"plugins\",\"entries\":[]}").is_err());
}

#[test]
fn etag_cache_and_ttl() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    http.push(
        OFFICIAL_PLUGINS,
        200,
        &[("etag", "\"v1\"")],
        &catalogue_json(&"a".repeat(64)),
    );
    let (c, info) = m.fetch_catalogue(OFFICIAL_PLUGINS, false).unwrap();
    assert_eq!(c.entries.len(), 1);
    assert!(!info.from_cache);
    // Within TTL: no network at all.
    let (_, info) = m.fetch_catalogue(OFFICIAL_PLUGINS, false).unwrap();
    assert!(info.from_cache);
    assert_eq!(http.calls(), 1);
    // Forced refresh revalidates with If-None-Match; 304 serves cache.
    http.push(OFFICIAL_PLUGINS, 304, &[], b"");
    let (_, info) = m.fetch_catalogue(OFFICIAL_PLUGINS, true).unwrap();
    assert!(info.revalidated);
    let seen = http.seen.lock().unwrap();
    assert!(
        seen[1]
            .1
            .iter()
            .any(|(k, v)| k == "If-None-Match" && v == "\"v1\"")
    );
    assert!(
        !seen[1]
            .1
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization")),
        "never send tokens"
    );
}

#[test]
fn rate_limit_falls_back_to_cache() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    let url = "https://api.github.com/repos/alice/aurora/releases/latest";
    http.push(
        url,
        403,
        &[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "9999999999"),
        ],
        b"",
    );
    assert!(matches!(
        m.get_cached(url, true, 1000),
        Err(MarketError::RateLimited(_))
    ));
    // While limited, api.github.com is not contacted again.
    assert!(matches!(
        m.get_cached(url, true, 1000),
        Err(MarketError::RateLimited(_))
    ));
    assert_eq!(http.calls(), 1);
    // Raw catalogue host is not the API and keeps working; cached data is served when limited.
    http.push(OFFICIAL_PLUGINS, 200, &[], &catalogue_json(&"a".repeat(64)));
    m.fetch_catalogue(OFFICIAL_PLUGINS, true).unwrap();
    http.push(OFFICIAL_PLUGINS, 429, &[("x-ratelimit-reset", "9999999999")], b"");
    let (_, info) = m.fetch_catalogue(OFFICIAL_PLUGINS, true).unwrap();
    assert!(info.warning.is_some());
}

#[test]
fn retries_transient_errors_with_backoff() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    http.push(OFFICIAL_THEMES, 502, &[], b"");
    http.push(OFFICIAL_THEMES, 503, &[], b"");
    http.push(
        OFFICIAL_THEMES,
        200,
        &[],
        br#"{"schema":1,"kind":"themes","entries":[]}"#,
    );
    let (c, _) = m.fetch_catalogue(OFFICIAL_THEMES, true).unwrap();
    assert_eq!(c.kind, CatalogueKind::Themes);
    assert_eq!(http.calls(), 3);
}

#[test]
fn network_down_without_cache_is_an_error_not_a_panic() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    assert!(matches!(
        m.fetch_catalogue(OFFICIAL_PLUGINS, true),
        Err(MarketError::Network(_))
    ));
    http.push(OFFICIAL_PLUGINS, 404, &[], b"");
    assert!(matches!(
        m.fetch_catalogue(OFFICIAL_PLUGINS, true),
        Err(MarketError::NotFound(_))
    ));
}

#[test]
fn redirects_are_checked() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    let body = b"hello";
    let sha = sha256_hex(body);
    let url = "https://github.com/alice/aurora/releases/download/v1.2.0/aurora.emberplugin";
    http.push(
        url,
        302,
        &[("location", "https://objects.githubusercontent.com/abc")],
        b"",
    );
    http.push("https://objects.githubusercontent.com/abc", 200, &[], body);
    assert_eq!(m.download_verified(url, &sha, 100).unwrap(), body);
    http.push(url, 302, &[("location", "https://evil.example/payload")], b"");
    assert!(matches!(
        m.download_verified(url, &sha, 100),
        Err(MarketError::Blocked(_))
    ));
}

#[test]
fn checksum_and_size_enforced() {
    let http = MockHttp::default();
    let (_d, m) = market(&http);
    let url = "https://github.com/a/b/releases/download/v1/x.emberplugin";
    http.push(url, 200, &[], b"tampered");
    assert_eq!(
        m.download_verified(url, &"0".repeat(64), 100),
        Err(MarketError::Checksum)
    );
    http.push(url, 200, &[], &[0u8; 200]);
    assert!(matches!(
        m.download_verified(url, &"0".repeat(64), 100),
        Err(MarketError::TooLarge(_))
    ));
    assert_eq!(m.download_verified(url, "", 100), Err(MarketError::NoChecksum));
}

#[test]
fn upstream_release_parsing() {
    let json = serde_json::json!({
        "tag_name": "v1.3.0", "draft": false, "prerelease": false, "body": "Fixes",
        "assets": [
            {"name": "notes.txt", "browser_download_url": "https://github.com/a/b/x", "size": 1},
            {"name": "aurora-1.3.0.emberplugin", "browser_download_url": "https://github.com/a/b/releases/download/v1.3.0/aurora-1.3.0.emberplugin",
             "size": 4096, "digest": "sha256:abababababababababababababababababababababababababababababababab"}
        ]
    });
    let r = UpstreamRelease::from_github_json(json.to_string().as_bytes(), ".emberplugin")
        .unwrap()
        .unwrap();
    assert_eq!(r.version, "1.3.0");
    assert_eq!(r.sha256.as_deref().map(str::len), Some(64));
    let pre = serde_json::json!({"tag_name": "v2", "prerelease": true, "assets": []});
    assert!(
        UpstreamRelease::from_github_json(pre.to_string().as_bytes(), ".emberplugin")
            .unwrap()
            .is_none()
    );
}

#[test]
fn report_link_is_encoded() {
    let u = Market::report_url(CatalogueKind::Plugins, "io.x.y", "1.0.0");
    assert!(u.starts_with(REPORT_PLUGIN_URL));
    assert!(!u.contains(' '));
}
