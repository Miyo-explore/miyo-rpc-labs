//! [`http_connectivity_check`]: the raw-HTTP connectivity check,
//! independent of JSON-RPC.

use crate::diagnostics::helpers::fail_result;
use crate::diagnostics::types::{CheckResult, CheckStatus, IssueCategory};
use crate::error::MiyoError;
use crate::output::sanitize_url;
use serde_json::Value;
use std::time::Duration;

/// Check raw HTTP connectivity and status code — independent of JSON-RPC.
///
/// `follow_redirects` mirrors the `RpcClient` policy: follow by default, but
/// when false (the `--no-follow-redirects` flag) a 3xx response is reported
/// as a redirect failure instead of being followed to a different host.
pub async fn http_connectivity_check(
    url: &str,
    timeout: Duration,
    user_agent: &str,
    follow_redirects: bool,
) -> CheckResult {
    let endpoint = sanitize_url(url);
    let timestamp = chrono::Utc::now().to_rfc3339();
    let method = "httpConnectivity";

    // We use a plain reqwest client here (not RpcClient) to check raw HTTP.
    let client = match reqwest::Client::builder()
        .timeout(timeout)
        .redirect(if follow_redirects {
            reqwest::redirect::Policy::default()
        } else {
            reqwest::redirect::Policy::none()
        })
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
    let response = client.get(url).send().await;
    let duration = started.elapsed();

    match response {
        Ok(resp) => {
            let status = resp.status().as_u16();

            // With redirect following disabled, a 3xx is a failure, not a
            // silently-followed hop: the probe never reached the endpoint
            // itself, so it cannot vouch for the endpoint's reachability.
            if !follow_redirects && (300..400).contains(&status) {
                let location = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("<no Location header>")
                    .to_string();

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
