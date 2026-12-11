//! [`http_connectivity_check`]: the raw-HTTP connectivity check,
//! independent of JSON-RPC.

use crate::diagnostics::helpers::fail_result;
use crate::diagnostics::types::{CheckResult, CheckStatus, IssueCategory};
use crate::error::MiyoError;
use crate::output::sanitize_url;
use crate::url_guard::{
    redirect_policy, redirect_rejection_reason, validate_url_sync, GuardOptions, PinnedResolver,
    ValidatedEndpoint,
};
use serde_json::Value;
use std::time::Duration;

/// Check raw HTTP connectivity and status code — independent of JSON-RPC.
///
/// `follow_redirects` mirrors the `RpcClient` policy: follow by default, but
/// when false (the `--no-follow-redirects` flag) a 3xx response is reported
/// as a redirect failure instead of being followed to a different host.
///
/// The endpoint URL is validated before any request is sent (see
/// [`crate::url_guard::validate_url_sync`]): loopback, private,
/// link-local, and other non-global targets are rejected unless
/// `allow_private` is set, and cloud metadata addresses are never
/// allowed. Connections dial only the validated addresses, and
/// redirects stay on the same host.
pub async fn http_connectivity_check(
    url: &str,
    timeout: Duration,
    user_agent: &str,
    follow_redirects: bool,
    allow_private: bool,
) -> CheckResult {
    let endpoint = sanitize_url(url);
    let timestamp = chrono::Utc::now().to_rfc3339();
    let method = "httpConnectivity";
    let validated = match validate_url_sync(url, &GuardOptions { allow_private }) {
        Ok(v) => v,
        Err(e) => {
            return fail_result(
                method,
                &endpoint,
                timestamp,
                &e,
                format!("Validate endpoint URL {endpoint}."),
            );
        }
    };
    http_connectivity_check_with_validated(&validated, timeout, user_agent, follow_redirects).await
}

/// The connectivity probe for an already-validated endpoint: no DNS
/// lookup is performed here, and the client dials exactly the
/// validated addresses.
pub(crate) async fn http_connectivity_check_with_validated(
    validated: &ValidatedEndpoint,
    timeout: Duration,
    user_agent: &str,
    follow_redirects: bool,
) -> CheckResult {
    let endpoint = sanitize_url(&validated.original);
    let timestamp = chrono::Utc::now().to_rfc3339();
    let method = "httpConnectivity";

    // We use a plain reqwest client here (not RpcClient) to check raw HTTP.
    // It gets the same pinned resolver and redirect policy as the
    // JSON-RPC client, so the probe cannot reach a host the RPC calls
    // cannot.
    let policy = if follow_redirects {
        redirect_policy(
            &validated.url,
            &GuardOptions {
                allow_private: validated.allow_private,
            },
        )
    } else {
        reqwest::redirect::Policy::none()
    };
    let client = match reqwest::Client::builder()
        .timeout(timeout)
        .redirect(policy)
        .dns_resolver(PinnedResolver::new(validated))
        // No proxy: a proxy would resolve the endpoint itself and dial
        // it, bypassing the pinned resolver — see `RpcClient`.
        .no_proxy()
        .user_agent(user_agent)
        .build()
    {
        Ok(c) => c,
        Err(_e) => {
            return fail_result(
                method,
                &endpoint,
                timestamp,
                &MiyoError::Network("failed to build HTTP client".to_string()),
                format!("Construct an HTTP client for {endpoint}."),
            );
        }
    };

    let started = std::time::Instant::now();
    let response = client.get(validated.original.as_str()).send().await;
    let duration = started.elapsed();

    match response {
        Ok(resp) => {
            let status = resp.status().as_u16();

            // With redirect following disabled, a 3xx is a failure, not a
            // silently-followed hop: the probe never reached the endpoint
            // itself, so it cannot vouch for the endpoint's reachability.
            if !follow_redirects && (300..400).contains(&status) {
                // The Location is server-controlled text: sanitize it
                // before it enters the report, like every other URL.
                let location = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(sanitize_url)
                    .unwrap_or_else(|| "<no Location header>".to_string());

                let mut details = serde_json::Map::new();
                details.insert("endpoint_reachable".to_string(), Value::Bool(true));
                details.insert(
                    "http_status".to_string(),
                    Value::Number(serde_json::Number::from(status)),
                );
                details.insert(
                    "redirect_location".to_string(),
                    Value::String(location.clone()),
                );

                return CheckResult {
                    name: method.to_string(),
                    status: CheckStatus::Fail,
                    timestamp,
                    duration_ms: Some(duration.as_millis() as u64),
                    http_status: Some(status),
                    endpoint: endpoint.clone(),
                    details: Some(details),
                    error: Some(IssueCategory::HttpError),
                    error_message: Some(format!(
                        "HTTP {status} — redirect not followed (--no-follow-redirects)"
                    )),
                    evidence: Some(format!(
                        "Issued HTTP GET to {endpoint} with timeout {timeout:?} and User-Agent '{user_agent}'; server answered HTTP {status} with Location: {location} — redirect not followed because --no-follow-redirects is set."
                    )),
                };
            }

            let mut details = serde_json::Map::new();
            details.insert("endpoint_reachable".to_string(), Value::Bool(true));
            details.insert(
                "http_status".to_string(),
                Value::Number(serde_json::Number::from(status)),
            );

            CheckResult {
                name: method.to_string(),
                status: if status < 500 { CheckStatus::Pass } else { CheckStatus::Fail },
                timestamp,
                duration_ms: Some(duration.as_millis() as u64),
                http_status: Some(status),
                endpoint: endpoint.clone(),
                details: Some(details),
                error: if status >= 500 { Some(IssueCategory::HttpError) } else { None },
                error_message: if status >= 500 {
                    Some(format!("HTTP {status} — server error"))
                } else {
                    None
                },
                evidence: Some(format!(
                    "Issued HTTP GET to {endpoint} with timeout {timeout:?} and User-Agent '{user_agent}'."
                )),
            }
        }
        Err(e) if e.is_timeout() => fail_result(
            method,
            &endpoint,
            timestamp,
            &MiyoError::Timeout(timeout),
            format!("Issue HTTP GET to {endpoint}."),
        ),
        Err(e) if e.is_redirect() => {
            // The redirect policy refused a hop: report its reason
            // instead of a generic network failure.
            let reason = redirect_rejection_reason(&e)
                .map(|reason| format!("redirect rejected: {reason}"))
                .unwrap_or_else(|| "redirect failed".to_string());
            fail_result(
                method,
                &endpoint,
                timestamp,
                &MiyoError::Network(format!("{reason} for {endpoint}")),
                format!("Issue HTTP GET to {endpoint}."),
            )
        }
        Err(e) if e.is_connect() => fail_result(
            method,
            &endpoint,
            timestamp,
            &MiyoError::Network(format!("connection failed for {endpoint}")),
            format!("Issue HTTP GET to {endpoint}."),
        ),
        Err(_e) => fail_result(
            method,
            &endpoint,
            timestamp,
            &MiyoError::Network(format!("network failure for {endpoint}")),
            format!("Issue HTTP GET to {endpoint}."),
        ),
    }
}
