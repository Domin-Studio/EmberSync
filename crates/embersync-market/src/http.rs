//! Minimal HTTP abstraction (so tests can use a scripted mock) and the real ureq client.

use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub trait Http: Send + Sync {
    /// One GET without following redirects. `limit` caps the body size.
    fn get(&self, url: &str, headers: &[(&str, String)], limit: usize) -> Result<HttpResponse, String>;
    fn backoff_base(&self) -> Duration {
        Duration::from_millis(500)
    }
}

pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqHttp {
    pub fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .max_redirects(0) // redirects are followed manually after host checks
            .http_status_as_error(false)
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(30)))
            .tls_config(tls)
            .build()
            .new_agent();
        Self { agent }
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str, headers: &[(&str, String)], limit: usize) -> Result<HttpResponse, String> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let mut resp = req.call().map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let body = if status == 200 {
            resp.body_mut()
                .with_config()
                .limit(limit as u64 + 1)
                .read_to_vec()
                .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}
