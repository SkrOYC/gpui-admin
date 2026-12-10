//! Reqwest-backed [`gpui_http_client::HttpClient`] running on a dedicated
//! Tokio runtime thread (ADR-003).
//!
//! # Shutdown ordering
//!
//! Dropping a Tokio runtime from inside a Tokio worker thread panics, and
//! dropping one with stalled I/O without a deadline can block process exit.
//! [`ReqwestHttpClient`] avoids both hazards by creating and dropping its
//! single-threaded Tokio runtime exclusively on a dedicated `gpui-admin-http`
//! OS thread. Calling [`ReqwestHttpClient::shutdown`] or dropping the last
//! reference signals that thread to exit `block_on`, runs
//! `Runtime::shutdown_timeout` with a bounded deadline, and joins the thread
//! (skipping the join only if called from the runtime thread itself).

use std::borrow::Cow;
use std::fmt;
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use futures::AsyncReadExt as _;
use futures::future::BoxFuture;
use gpui_http_client::http::header::{HeaderMap, HeaderName, HeaderValue};
use gpui_http_client::{
    AsyncBody, HttpClient, Inner, RedirectPolicy, Request, RequestTimeout, Response, Url,
};
use tokio::runtime::{Builder as RuntimeBuilder, Handle};
use tokio::sync::oneshot;
use tracing::Instrument as _;

use super::error::DataError;

/// Placeholder emitted in place of secret-classified header values in logs and
/// traces (RSK-10).
pub const REDACTED: &str = "[REDACTED]";

/// Default per-request timeout applied when a request carries no
/// [`RequestTimeout`] extension.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Default TCP/TLS connect timeout.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default upper bound for draining in-flight tasks during shutdown.
pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

static INSTALL_CRYPTO_PROVIDER: Once = Once::new();

fn ensure_rustls_crypto_provider() {
    INSTALL_CRYPTO_PROVIDER.call_once(|| {
        // Ignore Err when another component already installed a process-wide
        // provider; rustls requires a default provider when reqwest is built
        // with `rustls-no-provider`. Workspace pins `ring` across all crates.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Configuration for [`ReqwestHttpClient`].
#[derive(Clone, Debug)]
pub struct ReqwestHttpClientConfig {
    /// Default `User-Agent` header value advertised by [`HttpClient::user_agent`]
    /// and attached to requests that do not specify their own.
    pub user_agent: Option<HeaderValue>,
    /// Optional proxy URL advertised by [`HttpClient::proxy`] and configured on
    /// the underlying [`reqwest::Client`].
    pub proxy: Option<Url>,
    /// Default per-request timeout used when the incoming request has no
    /// [`RequestTimeout`] extension.
    pub default_timeout: Duration,
    /// Optional TCP/TLS connection establishment timeout.
    pub connect_timeout: Option<Duration>,
    /// Bounded wait applied when shutting down the dedicated Tokio runtime.
    pub shutdown_timeout: Duration,
}

impl Default for ReqwestHttpClientConfig {
    fn default() -> Self {
        Self {
            user_agent: None,
            proxy: None,
            default_timeout: DEFAULT_REQUEST_TIMEOUT,
            connect_timeout: Some(DEFAULT_CONNECT_TIMEOUT),
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
        }
    }
}

/// Error returned when [`ReqwestHttpClient`] cannot be constructed.
#[derive(Debug, thiserror::Error)]
pub enum HttpClientBuildError {
    /// The underlying [`reqwest::Client`] failed to initialize.
    #[error("failed to build reqwest client: {0}")]
    Client(#[source] reqwest::Error),
    /// The dedicated Tokio runtime thread could not be spawned or initialized.
    #[error("failed to start dedicated HTTP runtime thread: {0}")]
    Runtime(#[source] std::io::Error),
}

struct RuntimeThread {
    handle: Handle,
    state: Mutex<RuntimeState>,
}

struct RuntimeState {
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
}

impl RuntimeThread {
    fn spawn(shutdown_timeout: Duration) -> Result<Self, std::io::Error> {
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<Handle, std::io::Error>>(1);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        let join_handle = thread::Builder::new()
            .name("gpui-admin-http".to_owned())
            .spawn(move || {
                let runtime = match RuntimeBuilder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                let handle = runtime.handle().clone();
                if init_tx.send(Ok(handle)).is_err() {
                    runtime.shutdown_timeout(shutdown_timeout);
                    return;
                }

                // Park the dedicated thread until shutdown is signaled or the
                // sender is dropped.
                runtime.block_on(async move {
                    let _ = shutdown_rx.await;
                });

                // Bounded drain guarantees clean exit without hanging on
                // stalled sockets.
                runtime.shutdown_timeout(shutdown_timeout);
            })?;

        let handle = match init_rx.recv() {
            Ok(Ok(handle)) => handle,
            Ok(Err(err)) => {
                let _ = join_handle.join();
                return Err(err);
            }
            Err(_) => {
                let _ = join_handle.join();
                return Err(std::io::Error::other(
                    "HTTP runtime thread exited before initialization completed",
                ));
            }
        };

        Ok(Self {
            handle,
            state: Mutex::new(RuntimeState {
                shutdown_tx: Some(shutdown_tx),
                join_handle: Some(join_handle),
            }),
        })
    }

    fn is_shut_down(&self) -> bool {
        let guard = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.shutdown_tx.is_none()
    }

    fn shutdown(&self) {
        let (shutdown_tx, join_handle) = {
            let mut guard = match self.state.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            (guard.shutdown_tx.take(), guard.join_handle.take())
        };

        if let Some(tx) = shutdown_tx {
            let _ = tx.send(());
        }

        if let Some(join_handle) = join_handle
            && join_handle.thread().id() != thread::current().id()
        {
            let _ = join_handle.join();
        }
    }
}

impl Drop for RuntimeThread {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Thin `reqwest`-backed [`HttpClient`] running on its own dedicated Tokio
/// runtime thread.
pub struct ReqwestHttpClient {
    client: reqwest::Client,
    config: ReqwestHttpClientConfig,
    runtime: Arc<RuntimeThread>,
}

impl fmt::Debug for ReqwestHttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReqwestHttpClient")
            .field("user_agent", &self.config.user_agent)
            .field("proxy", &self.config.proxy.as_ref().map(redact_url))
            .field("default_timeout", &self.config.default_timeout)
            .field("connect_timeout", &self.config.connect_timeout)
            .field("shutdown_timeout", &self.config.shutdown_timeout)
            .field("shut_down", &self.runtime.is_shut_down())
            .finish_non_exhaustive()
    }
}

impl ReqwestHttpClient {
    /// Builds a new client with [`ReqwestHttpClientConfig::default`].
    pub fn new() -> Result<Self, HttpClientBuildError> {
        Self::with_config(ReqwestHttpClientConfig::default())
    }

    /// Builds a new client with the provided configuration and starts its
    /// dedicated Tokio runtime thread.
    pub fn with_config(config: ReqwestHttpClientConfig) -> Result<Self, HttpClientBuildError> {
        ensure_rustls_crypto_provider();

        let client = build_reqwest_client(&config, &RedirectPolicy::NoFollow)?;
        let runtime =
            RuntimeThread::spawn(config.shutdown_timeout).map_err(HttpClientBuildError::Runtime)?;

        Ok(Self {
            client,
            config,
            runtime: Arc::new(runtime),
        })
    }

    /// Explicitly signals the dedicated Tokio runtime thread to drain within
    /// `shutdown_timeout` and waits for the thread to exit.
    ///
    /// Calling `shutdown` more than once is a no-op. Any subsequent [`HttpClient::send`]
    /// calls fail cleanly with a non-retryable [`DataError::Transport`].
    pub fn shutdown(&self) {
        self.runtime.shutdown();
    }

    /// Returns `true` once [`Self::shutdown`] has been invoked.
    pub fn is_shut_down(&self) -> bool {
        self.runtime.is_shut_down()
    }
}

fn build_reqwest_client(
    config: &ReqwestHttpClientConfig,
    redirect_policy: &RedirectPolicy,
) -> Result<reqwest::Client, HttpClientBuildError> {
    let mut builder = reqwest::Client::builder()
        .redirect(to_reqwest_redirect_policy(redirect_policy))
        .timeout(config.default_timeout);

    if let Some(connect_timeout) = config.connect_timeout {
        builder = builder.connect_timeout(connect_timeout);
    }

    if let Some(proxy_url) = &config.proxy {
        let proxy =
            reqwest::Proxy::all(proxy_url.as_str()).map_err(HttpClientBuildError::Client)?;
        builder = builder.proxy(proxy);
    }

    builder.build().map_err(HttpClientBuildError::Client)
}

fn to_reqwest_redirect_policy(policy: &RedirectPolicy) -> reqwest::redirect::Policy {
    match policy {
        RedirectPolicy::NoFollow => reqwest::redirect::Policy::none(),
        RedirectPolicy::FollowLimit(limit) => {
            reqwest::redirect::Policy::limited(usize::try_from(*limit).unwrap_or(usize::MAX))
        }
        RedirectPolicy::FollowAll => reqwest::redirect::Policy::limited(100),
    }
}

/// Returns `true` when `name` is classified as a secret header whose value must
/// never appear in logs or traces (RSK-10).
pub fn is_secret_header(name: &HeaderName) -> bool {
    let lower = name.as_str();
    matches!(
        lower,
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "apikey"
            | "api-key"
            | "x-api-key"
            | "x-auth-token"
            | "x-supabase-auth"
    ) || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("password")
        || lower.contains("credential")
}

/// Formats a single header value for diagnostics, replacing secret-classified
/// headers with [`REDACTED`].
pub fn redact_header_value<'a>(name: &HeaderName, value: &'a HeaderValue) -> Cow<'a, str> {
    if is_secret_header(name) {
        Cow::Borrowed(REDACTED)
    } else {
        Cow::Owned(String::from_utf8_lossy(value.as_bytes()).into_owned())
    }
}

struct RedactedHeaders<'a>(&'a HeaderMap);

impl fmt::Display for RedactedHeaders<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{")?;
        for (idx, (name, value)) in self.0.iter().enumerate() {
            if idx > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{name}: {}", redact_header_value(name, value))?;
        }
        f.write_str("}")
    }
}

/// Redacts embedded userinfo and sensitive query parameters from a URL string
/// before emitting it to logs or traces.
pub fn redact_uri(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(url) => redact_url(&url),
        Err(_) => raw.to_owned(),
    }
}

fn redact_url(url: &Url) -> String {
    let mut sanitized = url.clone();
    if !sanitized.username().is_empty() || sanitized.password().is_some() {
        let _ = sanitized.set_username(REDACTED);
        let _ = sanitized.set_password(None);
    }

    if sanitized.query().is_some() {
        let pairs: Vec<(String, String)> = sanitized
            .query_pairs()
            .map(|(k, v)| {
                let lower = k.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "apikey" | "api_key" | "key" | "token" | "access_token" | "secret" | "password"
                ) || lower.contains("secret")
                    || lower.contains("token")
                    || lower.contains("password")
                {
                    (k.into_owned(), REDACTED.to_owned())
                } else {
                    (k.into_owned(), v.into_owned())
                }
            })
            .collect();

        sanitized.query_pairs_mut().clear().extend_pairs(pairs);
    }

    sanitized.to_string()
}

/// Classifies a [`reqwest::Error`] into [`DataError::Transport`] with an
/// explicit `retryable` flag.
pub fn classify_reqwest_error(err: reqwest::Error) -> DataError {
    let retryable = is_retryable_reqwest_error(&err);
    DataError::transport(retryable, err)
}

fn is_retryable_reqwest_error(err: &reqwest::Error) -> bool {
    if err.is_timeout() || err.is_connect() || err.is_body() {
        return true;
    }
    if err.is_builder() || err.is_redirect() || err.is_decode() {
        return false;
    }
    // Generic request-send failures (e.g. connection reset / closed before
    // response) are retryable for idempotent reads; DataError::is_retryable
    // still prevents automatic retry of mutations.
    err.is_request()
}

/// Extracts a [`DataError`] from an [`anyhow::Error`] returned by
/// [`HttpClient::send`], wrapping any non-`DataError` failure as a
/// non-retryable [`DataError::Transport`].
pub fn into_data_error(err: anyhow::Error) -> DataError {
    match err.downcast::<DataError>() {
        Ok(data_err) => data_err,
        Err(other) => DataError::transport(false, other.to_string()),
    }
}

async fn drain_async_body(body: AsyncBody) -> Result<Vec<u8>, std::io::Error> {
    match body.0 {
        Inner::Empty => Ok(Vec::new()),
        Inner::Bytes(cursor) => {
            let pos = usize::try_from(cursor.position()).unwrap_or(usize::MAX);
            let inner = cursor.into_inner();
            if pos >= inner.len() {
                Ok(Vec::new())
            } else {
                Ok(inner[pos..].to_vec())
            }
        }
        Inner::AsyncReader(mut reader) => {
            let mut buf = Vec::new();
            reader.read_to_end(&mut buf).await?;
            Ok(buf)
        }
    }
}

impl HttpClient for ReqwestHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        self.config.user_agent.as_ref()
    }

    fn proxy(&self) -> Option<&Url> {
        self.config.proxy.as_ref()
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        if self.runtime.is_shut_down() {
            return Box::pin(async {
                Err(anyhow::Error::new(DataError::transport(
                    false,
                    "HTTP client runtime has shut down",
                )))
            });
        }

        let (parts, body) = req.into_parts();
        let timeout = parts
            .extensions
            .get::<RequestTimeout>()
            .map_or(self.config.default_timeout, |t| t.0);
        let redirect_policy = parts
            .extensions
            .get::<RedirectPolicy>()
            .cloned()
            .unwrap_or_default();

        let client = if redirect_policy == RedirectPolicy::NoFollow {
            Ok(self.client.clone())
        } else {
            build_reqwest_client(&self.config, &redirect_policy)
        };

        let user_agent = self.config.user_agent.clone();
        let runtime = Arc::clone(&self.runtime);
        let method = parts.method;
        let uri_str = parts.uri.to_string();
        let mut headers = parts.headers;

        if !headers.contains_key(gpui_http_client::http::header::USER_AGENT)
            && let Some(ua) = user_agent
        {
            headers.insert(gpui_http_client::http::header::USER_AGENT, ua);
        }

        let redacted_uri = redact_uri(&uri_str);
        tracing::debug!(
            target: "gpui_admin_core::provider::http",
            method = %method,
            uri = %redacted_uri,
            headers = %RedactedHeaders(&headers),
            timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            "dispatching HTTP request"
        );

        let (result_tx, result_rx) = oneshot::channel::<anyhow::Result<Response<AsyncBody>>>();

        let span = tracing::Span::current();
        runtime.handle.spawn(
            async move {
                let outcome = execute_request(
                    client,
                    method,
                    uri_str,
                    redacted_uri,
                    headers,
                    body,
                    timeout,
                )
                .await;
                let _ = result_tx.send(outcome);
            }
            .instrument(span),
        );

        Box::pin(async move {
            match result_rx.await {
                Ok(result) => result,
                Err(_) => Err(anyhow::Error::new(DataError::transport(
                    false,
                    "HTTP runtime cancelled in-flight request during shutdown",
                ))),
            }
        })
    }
}

async fn execute_request(
    client: Result<reqwest::Client, HttpClientBuildError>,
    method: gpui_http_client::Method,
    uri_str: String,
    redacted_uri: String,
    headers: HeaderMap,
    body: AsyncBody,
    timeout: Duration,
) -> anyhow::Result<Response<AsyncBody>> {
    let client = client.map_err(|err| anyhow::Error::new(DataError::transport(false, err)))?;

    let body_bytes = drain_async_body(body)
        .await
        .map_err(|err| anyhow::Error::new(DataError::transport(false, err)))?;

    let mut request_builder = client
        .request(method.clone(), &uri_str)
        .headers(headers)
        .timeout(timeout);

    if !body_bytes.is_empty() {
        request_builder = request_builder.body(body_bytes);
    }

    let response = match request_builder.send().await {
        Ok(resp) => resp,
        Err(err) => {
            let retryable = is_retryable_reqwest_error(&err);
            tracing::warn!(
                target: "gpui_admin_core::provider::http",
                method = %method,
                uri = %redacted_uri,
                retryable,
                timeout = err.is_timeout(),
                error = %err,
                "HTTP request failed"
            );
            return Err(anyhow::Error::new(classify_reqwest_error(err)));
        }
    };

    let status = response.status();
    let version = response.version();
    let response_headers = response.headers().clone();

    tracing::debug!(
        target: "gpui_admin_core::provider::http",
        method = %method,
        uri = %redacted_uri,
        status = status.as_u16(),
        headers = %RedactedHeaders(&response_headers),
        "received HTTP response"
    );

    let payload = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => {
            let retryable = is_retryable_reqwest_error(&err);
            tracing::warn!(
                target: "gpui_admin_core::provider::http",
                method = %method,
                uri = %redacted_uri,
                retryable,
                error = %err,
                "HTTP response body read failed"
            );
            return Err(anyhow::Error::new(classify_reqwest_error(err)));
        }
    };

    let mut builder = Response::builder().status(status).version(version);
    if let Some(map) = builder.headers_mut() {
        *map = response_headers;
    }

    let body = if payload.is_empty() {
        AsyncBody::empty()
    } else {
        AsyncBody::from(payload.to_vec())
    };

    builder
        .body(body)
        .map_err(|err| anyhow::Error::new(DataError::transport(false, err)))
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use futures::io::Cursor as AsyncCursor;
    use gpui_http_client::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, USER_AGENT};
    use gpui_http_client::{
        AsyncBody, Builder, HttpClient, HttpRequestExt as _, Method, StatusCode,
    };

    use super::*;
    use crate::provider::error::OperationKind;
    use crate::provider::test_support::block_on;

    struct TestServer {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        join: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start<F>(handler: F) -> Self
        where
            F: Fn(TcpStream) + Send + Sync + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            listener
                .set_nonblocking(true)
                .expect("set listener nonblocking");
            let addr = listener.local_addr().expect("local addr");
            let stop = Arc::new(AtomicBool::new(false));
            let stop_flag = Arc::clone(&stop);
            let handler = Arc::new(handler);

            let join = thread::spawn(move || {
                while !stop_flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let h = Arc::clone(&handler);
                            thread::spawn(move || h(stream));
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });

            Self {
                addr,
                stop,
                join: Some(join),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{}", self.addr, path)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    fn read_http_request(stream: &mut TcpStream) -> (String, String, Vec<u8>) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        let mut header_end = None;

        while header_end.is_none() {
            let n = stream.read(&mut chunk).expect("read request");
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
        }

        let header_end = header_end.expect("request headers");
        let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
        let first_line = head.lines().next().unwrap_or_default().to_owned();

        let content_length = head
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.eq_ignore_ascii_case("content-length") {
                    v.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);

        let mut body = buf[header_end..].to_vec();
        while body.len() < content_length {
            let n = stream.read(&mut chunk).expect("read body");
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }

        (first_line, head, body)
    }

    fn write_http_response(stream: &mut TcpStream, status: &str, extra_headers: &str, body: &[u8]) {
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }

    #[test]
    fn request_response_lifecycle_handles_bytes_and_reader_bodies() {
        let server = TestServer::start(|mut stream| {
            let (first_line, head, body) = read_http_request(&mut stream);
            if first_line.starts_with("GET /ping") {
                assert!(head.contains("user-agent: gpui-admin-test/1.0"));
                write_http_response(&mut stream, "200 OK", "X-Reply: pong\r\n", b"hello");
            } else if first_line.starts_with("POST /echo") {
                write_http_response(&mut stream, "201 Created", "", &body);
            } else {
                write_http_response(&mut stream, "404 Not Found", "", b"nope");
            }
        });

        let config = ReqwestHttpClientConfig {
            user_agent: Some(HeaderValue::from_static("gpui-admin-test/1.0")),
            ..ReqwestHttpClientConfig::default()
        };
        let client = ReqwestHttpClient::with_config(config).expect("build client");
        assert_eq!(
            client.user_agent().and_then(|v| v.to_str().ok()),
            Some("gpui-admin-test/1.0")
        );
        assert!(client.proxy().is_none());

        // GET with empty body
        let req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/ping"))
            .body(AsyncBody::empty())
            .expect("build GET");
        let resp = block_on(client.send(req)).expect("GET succeeds");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get("x-reply").and_then(|v| v.to_str().ok()),
            Some("pong")
        );
        let mut resp_body = Vec::new();
        block_on(resp.into_body().read_to_end(&mut resp_body)).expect("read body");
        assert_eq!(resp_body, b"hello");

        // POST with AsyncBody::from_reader streaming body
        let reader_body = AsyncBody::from_reader(AsyncCursor::new(b"streamed-payload".to_vec()));
        let req = Builder::new()
            .method(Method::POST)
            .uri(server.url("/echo"))
            .header(CONTENT_TYPE, "text/plain")
            .body(reader_body)
            .expect("build POST");
        let resp = block_on(client.send(req)).expect("POST succeeds");
        assert_eq!(resp.status(), StatusCode::CREATED);
        let mut echoed = Vec::new();
        block_on(resp.into_body().read_to_end(&mut echoed)).expect("read echo");
        assert_eq!(echoed, b"streamed-payload");
    }

    #[test]
    fn timeout_maps_to_retryable_transport_error_and_runtime_survives() {
        let server = TestServer::start(|mut stream| {
            let (first_line, _, _) = read_http_request(&mut stream);
            if first_line.starts_with("GET /slow") {
                thread::sleep(Duration::from_millis(400));
                write_http_response(&mut stream, "200 OK", "", b"too-late");
            } else {
                write_http_response(&mut stream, "200 OK", "", b"still-alive");
            }
        });

        let client = ReqwestHttpClient::new().expect("build client");

        let slow_req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/slow"))
            .timeout(Duration::from_millis(50))
            .body(AsyncBody::empty())
            .expect("build slow request");

        let Err(err) = block_on(client.send(slow_req)) else {
            panic!("slow request should time out");
        };
        let data_err = err
            .downcast_ref::<DataError>()
            .expect("error should downcast to DataError");
        assert!(
            matches!(
                data_err,
                DataError::Transport {
                    retryable: true,
                    ..
                }
            ),
            "expected retryable DataError::Transport, got {data_err:?}"
        );
        assert!(data_err.is_retryable(OperationKind::Read));
        assert!(!data_err.is_retryable(OperationKind::Mutation));

        // The dedicated Tokio runtime thread must remain healthy for subsequent requests.
        let fast_req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/fast"))
            .timeout(Duration::from_secs(2))
            .body(AsyncBody::empty())
            .expect("build fast request");

        let resp = block_on(client.send(fast_req)).expect("subsequent request must succeed");
        assert_eq!(resp.status(), StatusCode::OK);
        let mut payload = Vec::new();
        block_on(resp.into_body().read_to_end(&mut payload)).expect("read body");
        assert_eq!(payload, b"still-alive");
    }

    struct TestCaptureSubscriber;

    struct FieldRecorder(String);

    impl tracing::field::Visit for FieldRecorder {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
            let _ = fmt::Write::write_fmt(&mut self.0, format_args!(" {}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            let _ = fmt::Write::write_fmt(&mut self.0, format_args!(" {}={value}", field.name()));
        }
    }

    thread_local! {
        static THREAD_EVENTS: std::cell::RefCell<Option<Arc<Mutex<Vec<String>>>>> =
            const { std::cell::RefCell::new(None) };
    }

    static INSTALL_TEST_SUBSCRIBER: Once = Once::new();

    fn install_test_subscriber() {
        INSTALL_TEST_SUBSCRIBER.call_once(|| {
            let _ = tracing::subscriber::set_global_default(TestCaptureSubscriber);
        });
    }

    struct CaptureGuard;

    impl Drop for CaptureGuard {
        fn drop(&mut self) {
            THREAD_EVENTS.with(|slot| {
                *slot.borrow_mut() = None;
            });
        }
    }

    fn capture_thread_events(events: Arc<Mutex<Vec<String>>>) -> CaptureGuard {
        install_test_subscriber();
        THREAD_EVENTS.with(|slot| {
            *slot.borrow_mut() = Some(events);
        });
        CaptureGuard
    }

    impl tracing::Subscriber for TestCaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn register_callsite(
            &self,
            _metadata: &'static tracing::Metadata<'static>,
        ) -> tracing::subscriber::Interest {
            tracing::subscriber::Interest::always()
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            THREAD_EVENTS.with(|slot| {
                if let Some(events) = slot.borrow().as_ref() {
                    let mut recorder = FieldRecorder(String::new());
                    event.record(&mut recorder);
                    if let Ok(mut guard) = events.lock() {
                        guard.push(recorder.0);
                    }
                }
            });
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    #[test]
    fn authorization_and_secret_headers_are_redacted_in_traces_but_sent_on_wire() {
        let observed_auth = Arc::new(Mutex::new(String::new()));
        let observed_auth_server = Arc::clone(&observed_auth);

        let server = TestServer::start(move |mut stream| {
            let (_, head, _) = read_http_request(&mut stream);
            if let Some(auth_line) = head
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                && let Ok(mut guard) = observed_auth_server.lock()
            {
                *guard = auth_line.to_owned();
            }
            write_http_response(
                &mut stream,
                "200 OK",
                "Set-Cookie: session=resp-secret-777\r\n",
                b"ok",
            );
        });

        let client = ReqwestHttpClient::new().expect("build client");
        let events = Arc::new(Mutex::new(Vec::new()));
        let _guard = capture_thread_events(Arc::clone(&events));

        let req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/secure?apikey=query-secret-555&page=1"))
            .header(AUTHORIZATION, "Bearer top-secret-token-12345")
            .header("apikey", "sb-key-99999")
            .header(COOKIE, "sid=cookie-secret-888")
            .header("x-trace-check", "visible-marker")
            .body(AsyncBody::empty())
            .expect("build request");

        let resp = block_on(client.send(req)).expect("request succeeds");
        assert_eq!(resp.status(), StatusCode::OK);

        // Wire request carried the real Authorization header.
        let wire_auth = observed_auth.lock().expect("lock").clone();
        assert!(
            wire_auth.contains("Bearer top-secret-token-12345"),
            "server should receive real Authorization header, got: {wire_auth}"
        );

        // Trace output redacted every secret value while preserving non-secret fields.
        let captured = events.lock().expect("lock").join("\n");
        assert!(
            captured.contains(REDACTED),
            "expected {REDACTED} in captured traces: {captured}"
        );
        assert!(
            captured.contains("visible-marker"),
            "expected non-secret header in captured traces: {captured}"
        );
        for leaked in [
            "top-secret-token-12345",
            "sb-key-99999",
            "cookie-secret-888",
            "query-secret-555",
        ] {
            assert!(
                !captured.contains(leaked),
                "secret value {leaked:?} leaked into traces: {captured}"
            );
        }
    }

    #[test]
    fn clean_shutdown_is_idempotent_and_rejects_subsequent_requests() {
        let server = TestServer::start(|mut stream| {
            let _ = read_http_request(&mut stream);
            write_http_response(&mut stream, "200 OK", "", b"ok");
        });

        let client = ReqwestHttpClient::new().expect("build client");
        let req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/health"))
            .body(AsyncBody::empty())
            .expect("build request");
        let resp = block_on(client.send(req)).expect("request before shutdown succeeds");
        assert_eq!(resp.status(), StatusCode::OK);

        assert!(!client.is_shut_down());
        client.shutdown();
        assert!(client.is_shut_down());
        // Second shutdown is a safe no-op.
        client.shutdown();

        let after_req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/health"))
            .body(AsyncBody::empty())
            .expect("build request");
        let Err(err) = block_on(client.send(after_req)) else {
            panic!("request after shutdown must fail");
        };
        let data_err = into_data_error(err);
        assert!(matches!(
            data_err,
            DataError::Transport {
                retryable: false,
                ..
            }
        ));
    }

    #[test]
    fn redaction_helpers_cover_secret_headers_and_uris() {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("set-cookie"),
            HeaderValue::from_static("sid=resp-secret-777; HttpOnly"),
        );
        headers.insert(
            HeaderName::from_static("proxy-authorization"),
            HeaderValue::from_static("Basic dXNlcjpwYXNz"),
        );
        headers.insert(
            HeaderName::from_static("x-client-secret"),
            HeaderValue::from_static("very-secret"),
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let rendered = RedactedHeaders(&headers).to_string();
        assert!(rendered.contains("application/json"));
        assert!(rendered.contains(REDACTED));
        for secret in ["resp-secret-777", "dXNlcjpwYXNz", "very-secret"] {
            assert!(!rendered.contains(secret), "{secret} leaked in {rendered}");
        }

        let redacted = redact_uri("https://alice:s3cr3t@example.com/rest?token=abc&limit=10");
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("s3cr3t"));
        assert!(!redacted.contains("abc"));
        assert!(redacted.contains("limit=10"));
    }

    #[test]
    fn user_agent_header_can_be_overridden_per_request() {
        let server = TestServer::start(|mut stream| {
            let (_, head, _) = read_http_request(&mut stream);
            assert!(head.contains("user-agent: custom-override/2.0"));
            write_http_response(&mut stream, "200 OK", "", b"ok");
        });

        let config = ReqwestHttpClientConfig {
            user_agent: Some(HeaderValue::from_static("default-agent/1.0")),
            ..ReqwestHttpClientConfig::default()
        };
        let client = ReqwestHttpClient::with_config(config).expect("build client");

        let req = Builder::new()
            .method(Method::GET)
            .uri(server.url("/ua"))
            .header(USER_AGENT, "custom-override/2.0")
            .body(AsyncBody::empty())
            .expect("build request");
        let resp = block_on(client.send(req)).expect("request succeeds");
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
