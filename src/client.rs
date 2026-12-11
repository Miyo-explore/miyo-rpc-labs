//! HTTP client for sending JSON-RPC requests to Stellar RPC endpoints.
//!
//! All methods sanitize sensitive URL parameters before they appear in any
//! error message or log. The client never embeds credentials in error text.

use crate::error::{MiyoError, Result};
use crate::url_guard::{
    redirect_policy, redirect_rejection_reason, validate_url_sync, GuardOptions, PinnedResolver,
    ValidatedEndpoint,
};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Configuration for creating an [`RpcClient`].
#[derive(Debug, Clone)]
pub struct RpcClientConfig {
    /// Maximum time to wait for a single HTTP request to complete.
    pub timeout: Duration,
    /// Whether to follow HTTP redirects. Default: true.
    pub follow_redirects: bool,
    /// User-Agent string sent with requests.
    pub user_agent: String,
    /// Maximum response body size in bytes. Responses exceeding this are
    /// rejected as errors rather than buffered into memory.
    pub max_response_bytes: usize,
    /// Whether loopback, private (RFC1918), and unique-local (ULA)
    /// endpoint targets are allowed. Default: false — such targets are
    /// rejected before any request is made. Cloud metadata addresses
    /// stay blocked even when this is `true`.
    pub allow_private: bool,
}

/// Default maximum response body size: 10 MiB.
///
/// This is generous enough for any single Stellar JSON-RPC response
/// (the largest is `getLatestLedger` with `metadataXdr`), while preventing
/// unbounded memory consumption from misconfigured or malicious endpoints.
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

/// Truncate `s` to at most `max_bytes` bytes, floored to the largest UTF-8
/// char boundary at or below the limit, so the result is always valid
/// UTF-8. Byte-index slicing (`&s[..n]`) panics when `n` falls inside a
/// multi-byte character — which an untrusted endpoint controls via its
/// response body — so every truncation of provider text goes through
/// here. Never panics: the floor loop backs off at most 3 bytes (the
/// longest UTF-8 sequence), and yields the empty string when even the
/// first character does not fit.
fn truncate_str(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

impl Default for RpcClientConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(15),
            follow_redirects: true,
            user_agent: format!("miyo-rpc/{}", crate::VERSION),
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            allow_private: false,
        }
    }
}

impl RpcClientConfig {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            ..Default::default()
        }
    }

    /// Override the `User-Agent` header sent with requests.
    ///
    /// The default (`miyo-rpc/<VERSION>`) is unchanged when this is not
    /// called.
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Override the maximum response body size in bytes.
    ///
    /// The default ([`DEFAULT_MAX_RESPONSE_BYTES`]) is unchanged when this
    /// is not called.
    pub fn with_max_response_bytes(mut self, max_response_bytes: usize) -> Self {
        self.max_response_bytes = max_response_bytes;
        self
    }

    /// Override whether HTTP redirects are followed.
    ///
    /// The default (`true`) is unchanged when this is not called.
    pub fn with_follow_redirects(mut self, follow_redirects: bool) -> Self {
        self.follow_redirects = follow_redirects;
        self
    }

    /// Allow loopback, private (RFC1918), and unique-local (ULA)
    /// endpoint targets, for local development against a nearby RPC
    /// endpoint.
    ///
    /// The default (`false`) is unchanged when this is not called.
    /// Cloud metadata addresses stay blocked even with this enabled,
    /// and the redirect policy is unchanged (same-host only, no https
    /// downgrade).
    pub fn with_allow_private(mut self, allow_private: bool) -> Self {
        self.allow_private = allow_private;
        self
    }
}

/// A minimal JSON-RPC 2.0 client that talks to Stellar RPC endpoints.
pub struct RpcClient {
    http: Client,
    url: String,
    config: RpcClientConfig,
    /// Next JSON-RPC request id. Starts at 1 so the first request keeps
    /// the historical `"id": 1`; every later call from this client gets a
    /// distinct, monotonically increasing id. Per-client state (no shared
    /// global), allocated atomically so concurrent calls never collide.
    next_request_id: AtomicU64,
}

/// Raw HTTP-level response captured before JSON parsing.
#[derive(Debug)]
pub struct HttpResponseInfo {
    pub status: u16,
    pub duration: Duration,
    pub timestamp: DateTime<Utc>,
    pub headers_json: serde_json::Map<String, Value>,
}

impl RpcClient {
    /// Create a new client for the given endpoint URL.
    ///
    /// The URL is validated before anything is built or sent: the scheme
    /// must be http/https and the host must resolve to a global address
    /// (loopback, private, link-local, and other non-global targets are
    /// rejected unless the config allows private endpoints — cloud
    /// metadata addresses are never allowed). Connections dial only the
    /// addresses the validation returned, and redirects stay on the
    /// same host.
    ///
    /// For a domain host this performs one blocking system DNS lookup.
    /// Async callers that already validated the URL should build from
    /// the validated value with [`RpcClient::from_validated`] instead.
    pub fn new(url: &str, config: RpcClientConfig) -> Result<Self> {
        let validated = validate_url_sync(
            url,
            &GuardOptions {
                allow_private: config.allow_private,
            },
        )?;
        Self::from_validated(validated, config)
    }

    /// Create a client from an already-validated endpoint (see
    /// [`crate::url_guard::validate_url`]). No DNS lookup is performed
    /// here: the client dials exactly the validated addresses.
    pub(crate) fn from_validated(
        validated: ValidatedEndpoint,
        config: RpcClientConfig,
    ) -> Result<Self> {
        let policy = if config.follow_redirects {
            redirect_policy(
                &validated.url,
                &GuardOptions {
                    allow_private: validated.allow_private,
                },
            )
        } else {
            reqwest::redirect::Policy::none()
        };

        let client = Client::builder()
            .timeout(config.timeout)
            .redirect(policy)
            .dns_resolver(PinnedResolver::new(&validated))
            // No proxy: a proxy would resolve the endpoint itself and
            // dial it, bypassing the pinned resolver (and the redirect
            // policy's host checks) entirely. The tool connects directly
            // to the endpoint it validated.
            .no_proxy()
            .user_agent(&config.user_agent)
            .build()
            .map_err(|e| MiyoError::Network(format!("failed to build HTTP client: {e}")))?;

        Ok(Self {
            http: client,
            url: validated.original,
            config,
            next_request_id: AtomicU64::new(1),
        })
    }

    /// The sanitized endpoint URL (query params with keys like 'key', 'token',
    /// 'secret' are redacted).
    pub fn sanitized_url(&self) -> String {
        crate::output::sanitize_url(&self.url)
    }

    /// Send a JSON-RPC request and return the HTTP-level info plus the parsed
    /// response body (as a [`serde_json::Value`] for flexible inspection).
    pub async fn call_raw(
        &self,
        method: &str,
        params: Option<Value>,
    ) -> Result<(HttpResponseInfo, Value)> {
        // Allocate a fresh id for this request: the response must echo
        // this exact id (validated below), so a stale or mismatched
        // response can never be accepted as this call's answer.
        let request_id = self.next_request_id.fetch_add(1, Ordering::SeqCst);
        let request_body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": method,
            "params": params,
        });

        let started = Instant::now();
        let timestamp = Utc::now();
        let response = self
            .http
            .post(&self.url)
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await;

        let duration = started.elapsed();

        let mut response = match response {
            Ok(r) => r,
            Err(e) if e.is_timeout() => return Err(MiyoError::Timeout(self.config.timeout)),
            Err(e) if e.is_redirect() => {
                // The redirect policy refused a hop (cross-host,
                // downgrade, hop budget, blocked target): surface the
                // policy's reason instead of a generic "request failed".
                // The endpoint is sanitized first, as above.
                let endpoint = crate::output::sanitize_url(&self.url);
                let detail = redirect_rejection_reason(&e)
                    .map(|reason| format!("redirect rejected for {endpoint}: {reason}"))
                    .unwrap_or_else(|| format!("redirect failed for {endpoint}"));
                return Err(MiyoError::Network(detail));
            }
            Err(e) => {
                // Redact the endpoint URL before embedding it in an error
                // message — reqwest's Display output may include the raw URL
                // (which can carry credentials in userinfo).
                let endpoint = crate::output::sanitize_url(&self.url);
                let detail = if e.is_connect() {
                    "connection failed".to_string()
                } else {
                    "request failed".to_string()
                };
                return Err(MiyoError::Network(format!("{detail} for {endpoint}")));
            }
        };

        let status = response.status().as_u16();
        let headers = response.headers().clone();

        // Read the body incrementally, enforcing a size cap so a misconfigured
        // or malicious endpoint cannot exhaust memory.
        let max = self.config.max_response_bytes;
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    bytes.extend_from_slice(&chunk);
                    if bytes.len() > max {
                        return Err(MiyoError::HttpError {
                            status,
                            body: format!(
                                "response body exceeds maximum size of {} bytes (got {})",
                                max,
                                bytes.len()
                            ),
                            retry_after: None,
                        });
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    return Err(MiyoError::Network(format!(
                        "failed to read response body: {e}"
                    )));
                }
            }
        }

        let headers_json: serde_json::Map<String, Value> = headers
            .iter()
            .map(|(k, v)| {
                let val = v.to_str().unwrap_or("<invalid header>").to_string();
                (k.as_str().to_lowercase(), Value::String(val))
            })
            .collect();

        let info = HttpResponseInfo {
            status,
            duration,
            timestamp,
            headers_json,
        };

        if status != 200 {
            let body_str = String::from_utf8_lossy(&bytes).to_string();
            let truncated = if body_str.len() > 500 {
                format!("{}... (truncated)", truncate_str(&body_str, 500))
            } else {
                body_str.clone()
            };

            // For a 429, preserve the raw `Retry-After` header verbatim. It may
            // be delta-seconds or an HTTP-date; we never parse it into a
            // duration here and never invent a value when it is absent.
            let retry_after = if status == 429 {
                headers
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            } else {
                None
            };

            return Err(MiyoError::HttpError {
                status,
                body: truncated,
                retry_after,
            });
        }

        // Parse JSON — but don't leak the raw body on error (it may contain
        // sensitive data embedded by a misconfigured proxy). Use a hash instead.
        let parsed: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => {
                return Err(MiyoError::InvalidJson {
                    raw: format!(
                        "<{}-byte body not shown for security — content-type may be wrong or body is non-JSON>",
                        bytes.len()
                    ),
                });
            }
        };

        // This client targets Stellar Soroban RPC, whose endpoints echo
        // the numeric request id on every response, including errors.
        // Numeric exact-match validation is therefore deliberately
        // fail-closed here; it is not a claim that every JSON-RPC
        // implementation uses numeric ids.
        //
        // The response must carry this request's id. A missing, non-numeric,
        // or different id means the response does not belong to this call —
        // stale, duplicated, or misattributed — and is rejected as malformed
        // before anything else reads the envelope. The offending value is
        // never echoed: it is provider-controlled text and has no place in
        // an error message (only the fact of the mismatch is reported).
        match parsed.get("id") {
            Some(Value::Number(n)) if n.as_u64() == Some(request_id) => {}
            Some(Value::Number(_)) => {
                return Err(MiyoError::MalformedStructure(
                    "JSON-RPC response 'id' does not match the request id".to_string(),
                ));
            }
            Some(_) => {
                return Err(MiyoError::MalformedStructure(
                    "JSON-RPC response 'id' is not a number".to_string(),
                ));
            }
            None => {
                return Err(MiyoError::MalformedStructure(
                    "missing 'id' field in response".to_string(),
                ));
            }
        }

        Ok((info, parsed))
    }

    /// Send a JSON-RPC request and deserialize the `result` field.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Option<Value>,
    ) -> Result<(HttpResponseInfo, T)> {
        let (info, parsed) = self.call_raw(method, params).await?;

        // Validate JSON-RPC envelope.
        let jsonrpc = parsed
            .get("jsonrpc")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                MiyoError::MalformedStructure("missing 'jsonrpc' field in response".to_string())
            })?;

        if jsonrpc != "2.0" {
            return Err(MiyoError::MalformedStructure(format!(
                "expected jsonrpc '2.0', got '{jsonrpc}'"
            )));
        }

        // Check for JSON-RPC error object.
        if let Some(err) = parsed.get("error") {
            let code = err.get("code").and_then(|v| v.as_i64()).ok_or_else(|| {
                MiyoError::MalformedStructure(
                    "JSON-RPC error object missing 'code' field".to_string(),
                )
            })? as i32;
            let message = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("no message")
                .to_string();
            let data = err.get("data").and_then(|v| v.as_str()).map(|s| {
                if s.len() > 500 {
                    format!("{}... (truncated)", truncate_str(s, 500))
                } else {
                    s.to_string()
                }
            });

            return Err(MiyoError::JsonRpcError {
                code,
                message,
                data,
            });
        }

        // Extract result.
        let result = parsed.get("result").ok_or_else(|| {
            MiyoError::MalformedStructure("missing 'result' field in response".to_string())
        })?;

        let typed: T = serde_json::from_value(result.clone()).map_err(|e| {
            MiyoError::MalformedStructure(format!(
                "failed to deserialize result for method '{method}': {e}"
            ))
        })?;

        Ok((info, typed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client built from a validated endpoint dials the validated
    /// addresses and never re-resolves: the hostname here cannot be
    /// resolved by the system resolver at all, so both calls can only
    /// reach the mock through the pinned resolver — and the mock
    /// asserts the original hostname is still sent as the `Host`
    /// header.
    #[tokio::test]
    async fn pinned_client_dials_validated_addresses_only() {
        let mut server = mockito::Server::new_async().await;
        let port = server.socket_address().port();
        let mock = server
            .mock("POST", "/")
            .match_header("host", format!("pinned.test:{port}").as_str())
            .expect(2)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body_from_request(|req: &mockito::Request| {
                let req_id = req
                    .body()
                    .ok()
                    .and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok())
                    .and_then(|v| v.get("id").cloned())
                    .unwrap_or(serde_json::Value::from(1));
                serde_json::to_vec(&serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": { "status": "healthy" }
                }))
                .expect("valid JSON")
            })
            .create_async()
            .await;

        let validated = ValidatedEndpoint {
            url: url::Url::parse(&format!("http://pinned.test:{port}/")).expect("valid URL"),
            original: format!("http://pinned.test:{port}/"),
            host: "pinned.test".to_string(),
            addresses: vec![std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1))],
            allow_private: true,
        };
        let config = RpcClientConfig::new(Duration::from_secs(5)).with_allow_private(true);
        let client = RpcClient::from_validated(validated, config).expect("client builds");
        for _ in 0..2 {
            let result = client.call::<serde_json::Value>("getHealth", None).await;
            assert!(result.is_ok(), "pinned call must succeed: {result:?}");
        }
        mock.assert_async().await;
    }
}
