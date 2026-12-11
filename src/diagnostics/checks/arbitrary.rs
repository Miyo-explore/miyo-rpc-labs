//! [`ArbitraryMethodCheck`]: a probe for a single user-specified
//! JSON-RPC method.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{describe_params, fail_result, insert_result};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use serde_json::Value;

/// A probe for a single user-specified JSON-RPC method.
///
/// Unlike [`SimpleMethodCheck`], this carries caller-supplied `params` and does
/// not assume a fixed result shape: the parsed `result` is represented in the
/// report as-is (object keys merged into `details`, non-objects under
/// `result`), with explicit truncation metadata when it exceeds the size cap.
#[derive(Clone)]
pub struct ArbitraryMethodCheck {
    pub method_name: String,
    pub params: Option<Value>,
}

impl std::fmt::Debug for ArbitraryMethodCheck {
    /// Debug output never includes `params`: a derived `Debug` would print raw
    /// caller-supplied values (which may be secrets) into any log or trace.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArbitraryMethodCheck")
            .field("method_name", &self.method_name)
            .field("params", &"<redacted>")
            .finish()
    }
}

impl RpcCheck for ArbitraryMethodCheck {
    fn name(&self) -> &str {
        // The probe is always paired with the internal `httpConnectivity` check.
        // If the user's method name matches it, suffix the report name so
        // `aggregate()` (which matches by name) keeps both checks separate.
        if self.method_name == "httpConnectivity" {
            "httpConnectivity (probe)"
        } else {
            &self.method_name
        }
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        // An arbitrary probe is a single user-specified call by
        // definition: it must not read from — or populate — the shared
        // resolutions, so the context is accepted for the trait
        // contract and ignored.
        _ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        // Use a distinct report name when the probe method would otherwise
        // collide with the internal `httpConnectivity` check that always runs
        // alongside it. The wire request still uses the original method name.
        let report_name = if self.method_name == "httpConnectivity" {
            "httpConnectivity (probe)".to_string()
        } else {
            self.method_name.clone()
        };
        let method_name = self.method_name.clone();
        let params = self.params.clone();
        let params_desc = describe_params(&params);
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();

            match client.call::<Value>(&method_name, params).await {
                Ok((info, result)) => {
                    let duration_ms = info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String("Arbitrary JSON-RPC method probe.".to_string()),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    insert_result(&mut details, &result);

                    CheckResult {
                        name: report_name.clone(),
                        status: CheckStatus::Pass,
                        timestamp,
                        duration_ms: Some(duration_ms),
                        http_status: Some(info.status),
                        endpoint: endpoint.clone(),
                        details: if details.is_empty() { None } else { Some(details) },
                        error: None,
                        error_message: None,
                        evidence: Some(format!(
                            "Sent JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and {params_desc}."
                        )),
                    }
                }
                Err(e) => fail_result(
                    &report_name,
                    &endpoint,
                    timestamp,
                    &e,
                    format!("Send a JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and {params_desc}."),
                ),
            }
        })
    }
}
