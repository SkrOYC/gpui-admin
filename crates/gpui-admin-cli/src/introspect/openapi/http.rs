//! Minimal plain-HTTP GET for `--spec http://...` (local data APIs such as the
//! showcase backend). HTTPS needs a TLS client the CLI does not carry yet.

use std::io::{Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::time::Duration;

use super::super::Error;

const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn get(url: &str) -> Result<String, Error> {
    let rest = url.strip_prefix("http://").ok_or_else(|| {
        Error::Usage(format!(
            "{url}: only http:// URLs are fetched; download the document and pass its path"
        ))
    })?;
    let (authority, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_string()), |(a, p)| (a, format!("/{p}")));
    let address = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let unreachable = |e: std::io::Error| Error::Source(format!("cannot fetch {url}: {e}"));
    let socket = address
        .to_socket_addrs()
        .map_err(unreachable)?
        .next()
        .ok_or_else(|| Error::Source(format!("cannot resolve {authority}")))?;
    let mut stream = TcpStream::connect_timeout(&socket, TIMEOUT).map_err(unreachable)?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(unreachable)?;
    write!(
        stream,
        "GET {path} HTTP/1.0\r\nHost: {authority}\r\nAccept: application/openapi+json, application/json\r\nConnection: close\r\n\r\n"
    )
    .map_err(unreachable)?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).map_err(unreachable)?;
    let response = String::from_utf8(response)
        .map_err(|_| Error::Source(format!("{url}: response is not UTF-8")))?;
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| Error::Source(format!("{url}: malformed HTTP response")))?;
    let status = head.lines().next().unwrap_or_default();
    if status.split_whitespace().nth(1) != Some("200") {
        return Err(Error::Source(format!("{url}: {status}")));
    }
    Ok(body.to_string())
}
