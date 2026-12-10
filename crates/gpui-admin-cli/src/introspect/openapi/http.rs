//! HTTP/HTTPS GET for `--spec http://...` and `--spec https://...`
//! (reusing the CLI's rustls/ring TLS stack and webpki roots).

use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::super::Error;

const TIMEOUT: Duration = Duration::from_secs(10);
const ACCEPT: &str = "application/openapi+json, application/json, application/yaml, text/yaml";

pub(crate) fn get(url: &str) -> Result<String, Error> {
    get_with_roots(url, RootCerts::WebPki)
}

pub(crate) fn get_with_roots(url: &str, roots: RootCerts) -> Result<String, Error> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(Error::Usage(format!(
            "{}: only http:// and https:// URLs are supported; pass a local file path instead",
            redact_url(url)
        )));
    }
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(roots)
        .build();
    let config = Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .tls_config(tls)
        .build();
    let agent: Agent = config.into();
    let mut response = agent
        .get(url)
        .header("Accept", ACCEPT)
        .call()
        .map_err(|e| Error::Source(format!("cannot fetch {}: {e}", redact_url(url))))?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|e| Error::Source(format!("cannot read {}: {e}", redact_url(url))))
}

/// Strips any `userinfo@` segment before placing a URL in an error message.
fn redact_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    if let Some((_, host)) = authority.rsplit_once('@') {
        format!("{scheme}://{host}{path}")
    } else {
        url.to_string()
    }
}
