use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::error::{X0uError, X0uResult};
use crate::platform::SecretString;

const MAX_HTTP_REQUEST_BYTES: usize = 8192;
const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(5);

const SUCCESS_HTML: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><title>X0U Sign-In</title></head><body><h2>X0U Sign-In Complete</h2><p>You may close this browser tab and return to X0U.</p></body></html>";
const ERROR_HTML: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><title>X0U Sign-In</title></head><body><h2>X0U Sign-In Failed</h2><p>Authentication did not complete. Please return to X0U.</p></body></html>";

pub struct LoopbackListener {
    listener: TcpListener,
    port: u16,
}

impl LoopbackListener {
    /// Binds an ephemeral port on IPv4 loopback (`127.0.0.1:0`) for `http://localhost:<port>`.
    pub async fn bind_ipv4() -> X0uResult<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| X0uError::Auth(format!("failed binding localhost callback listener: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| X0uError::Auth(format!("failed reading callback listener port: {e}")))?
            .port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    /// Waits for a single valid OAuth callback, enforcing peer loopback, Host, method,
    /// path, request size, duplicate-param rejection, constant-time state, timeout, and cancellation.
    pub async fn wait_for_code(
        self,
        expected_state: &SecretString,
        timeout: Duration,
        mut cancel_rx: watch::Receiver<bool>,
    ) -> X0uResult<SecretString> {
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => {
                    return Err(X0uError::Auth("Microsoft sign-in timed out waiting for browser callback".into()));
                }
                changed = cancel_rx.changed() => {
                    if changed.is_err() || *cancel_rx.borrow() {
                        return Err(X0uError::Auth("Microsoft sign-in was cancelled".into()));
                    }
                }
                accept_res = self.listener.accept() => {
                    let (mut stream, peer) = accept_res
                        .map_err(|e| X0uError::Auth(format!("callback accept failed: {e}")))?;

                    if !peer.ip().is_loopback() {
                        continue;
                    }

                    match handle_connection(&mut stream, peer, self.port, expected_state).await {
                        CallbackOutcome::IgnoreFavicon => continue,
                        CallbackOutcome::Success(code) => return Ok(code),
                        CallbackOutcome::Error(err) => return Err(err),
                    }
                }
            }
        }
    }
}

enum CallbackOutcome {
    IgnoreFavicon,
    Success(SecretString),
    Error(X0uError),
}

async fn handle_connection(
    stream: &mut TcpStream,
    peer: SocketAddr,
    expected_port: u16,
    expected_state: &SecretString,
) -> CallbackOutcome {
    if !peer.ip().is_loopback() {
        return CallbackOutcome::Error(X0uError::Auth("rejected non-loopback callback peer".into()));
    }

    let raw = match read_bounded_http_request(stream).await {
        Ok(bytes) => bytes,
        Err(err) => {
            let _ = write_http_response(stream, 400, ERROR_HTML).await;
            return CallbackOutcome::Error(err);
        }
    };

    let req_str = match std::str::from_utf8(&raw) {
        Ok(s) => s,
        Err(_) => {
            let _ = write_http_response(stream, 400, ERROR_HTML).await;
            return CallbackOutcome::Error(X0uError::Auth("malformed non-UTF8 callback request".into()));
        }
    };

    let mut lines = req_str.split("\r\n");
    let request_line = match lines.next() {
        Some(l) if !l.is_empty() => l,
        _ => {
            let _ = write_http_response(stream, 400, ERROR_HTML).await;
            return CallbackOutcome::Error(X0uError::Auth("empty HTTP callback request".into()));
        }
    };

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    if method != "GET" || !version.starts_with("HTTP/1.") || parts.next().is_some() {
        let _ = write_http_response(stream, 405, ERROR_HTML).await;
        return CallbackOutcome::Error(X0uError::Auth("invalid callback HTTP method".into()));
    }

    // Validate Host header
    let mut host_valid = false;
    let expected_localhost = format!("localhost:{expected_port}");
    let expected_ip = format!("127.0.0.1:{expected_port}");
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("host") {
                let h = val.trim().to_ascii_lowercase();
                if h == expected_localhost || h == expected_ip {
                    host_valid = true;
                }
            }
        }
    }
    if !host_valid {
        let _ = write_http_response(stream, 400, ERROR_HTML).await;
        return CallbackOutcome::Error(X0uError::Auth("invalid or missing callback Host header".into()));
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path == "/favicon.ico" {
        let _ = stream
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await;
        let _ = stream.shutdown().await;
        return CallbackOutcome::IgnoreFavicon;
    }

    if path != "/" {
        let _ = write_http_response(stream, 404, ERROR_HTML).await;
        return CallbackOutcome::Error(X0uError::Auth("unexpected callback path".into()));
    }

    match parse_and_validate_query(query, expected_state) {
        Ok(code) => {
            let _ = write_http_response(stream, 200, SUCCESS_HTML).await;
            CallbackOutcome::Success(code)
        }
        Err(err) => {
            let _ = write_http_response(stream, 400, ERROR_HTML).await;
            CallbackOutcome::Error(err)
        }
    }
}

async fn read_bounded_http_request(stream: &mut TcpStream) -> X0uResult<Vec<u8>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let read_future = async {
        loop {
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|e| X0uError::Auth(format!("failed reading callback request: {e}")))?;
            if n == 0 {
                break;
            }
            if buf.len() + n > MAX_HTTP_REQUEST_BYTES {
                return Err(X0uError::Auth(
                    "OAuth callback request exceeded maximum allowed size".into(),
                ));
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        Ok(buf)
    };

    tokio::time::timeout(SOCKET_READ_TIMEOUT, read_future)
        .await
        .map_err(|_| X0uError::Auth("timed out reading OAuth callback HTTP request".into()))?
}

fn parse_and_validate_query(query: &str, expected_state: &SecretString) -> X0uResult<SecretString> {
    let dummy_url = url::Url::parse(&format!("http://localhost/?{query}"))
        .map_err(|_| X0uError::Auth("malformed OAuth callback query string".into()))?;

    let mut seen_keys = HashSet::new();
    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut oauth_error: Option<String> = None;

    for (k, v) in dummy_url.query_pairs() {
        let key = k.into_owned();
        if matches!(
            key.as_str(),
            "code" | "state" | "error" | "error_description"
        ) && !seen_keys.insert(key.clone())
        {
            return Err(X0uError::Auth(format!(
                "duplicate OAuth callback parameter '{key}'"
            )));
        }

        match key.as_str() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => oauth_error = Some(v.into_owned()),
            _ => {}
        }
    }

    // Validate state BEFORE inspecting authorization code or error
    let returned_state = state.ok_or_else(|| {
        X0uError::Auth("OAuth callback missing state parameter".into())
    })?;
    let expected_bytes = expected_state.expose_secret().as_bytes();
    let actual_bytes = returned_state.as_bytes();
    let state_ok = expected_bytes.len() == actual_bytes.len()
        && bool::from(expected_bytes.ct_eq(actual_bytes));
    if !state_ok {
        return Err(X0uError::Auth("OAuth callback state validation failed".into()));
    }

    if let Some(err_code) = oauth_error {
        return Err(X0uError::Auth(format!(
            "Microsoft sign-in failed or was denied ({err_code})"
        )));
    }

    let auth_code = code.filter(|c| !c.is_empty()).ok_or_else(|| {
        X0uError::Auth("OAuth callback missing authorization code".into())
    })?;

    Ok(SecretString::new(auth_code))
}

async fn write_http_response(stream: &mut TcpStream, status: u16, body: &str) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.shutdown().await
}
