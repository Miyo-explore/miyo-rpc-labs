//! [`SimpleMethodCheck`]: a no-parameter built-in method check.

use crate::client::RpcClient;
use crate::diagnostics::helpers::fail_result;
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// A concrete check implementation for a Stellar RPC method that takes no params.
#[derive(Debug, Clone)]
pub struct SimpleMethodCheck {
    pub method_name: &'static str,
    pub description: &'static str,
    /// Field name in the result to extract as the "primary value" (optional).
    pub primary_field: Option<&'static str>,
    /// Field name that must be present (as a string) in the result for the
    /// check to pass. Unlike [`Self::primary_field`], which is only
    /// surfaced in `details` when present, a missing required field is a
    /// `Fail` (`missing_field` shape): a method that answers without its
    /// defining field has not proven anything. Only `getNetwork` sets
    /// this today (`passphrase` — the field `--expected-network`
    /// validates against, so a degenerate endpoint answering `{}` must
    /// not pass the network-identity gate).
    pub required_field: Option<&'static str>,
}

impl RpcCheck for SimpleMethodCheck {
    fn name(&self) -> &str {
        self.method_name
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        let method_name = self.method_name;
        let description = self.description;
        let primary_field = self.primary_field;
        let required_field = self.required_field;
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();

            match client.call::<Value>(method_name, None).await {
                Ok((info, result)) => {
                    // A required field that is absent (or not a string)
                    // fails the check: the method answered, but without
                    // the field its result is defined by.
                    if let Some(field) = required_field {
                        if result.get(field).and_then(Value::as_str).is_none() {
                            return fail_result(
                                method_name,
                                &endpoint,
                                timestamp,
                                &MiyoError::MissingField(format!(
                                    "{method_name} result has no usable '{field}' field"
                                )),
                                format!(
                                    "Sent JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and no params."
                                ),
                            );
                        }
                    }
                    let duration_ms = info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert("description".to_string(), Value::String(description.to_string()));
                    details.insert("http_status".to_string(), Value::Number(serde_json::Number::from(info.status)));

                    if let Some(field) = primary_field {
                        if let Some(val) = result.get(field) {
                            details.insert(field.to_string(), val.clone());
                        }
                    }

                    // Include the full result for the JSON report, but only
                    // for fields that are short and non-sensitive. A huge
                    // result must not bloat the report — and must not drop
                    // the short fields along with the blobs: getLatestLedger
                    // returns hundred-kilobyte headerXdr/metadataXdr, and
                    // an all-or-nothing size cap used to discard the whole
                    // result, leaving details without `id` — which made
                    // the ledger-health analysis (sequence + hash) blind
                    // on live endpoints.
                    let result_str = serde_json::to_string(&result);
                    if let Ok(s) = &result_str {
                        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(s) {
                            for (k, v) in map {
                                let short = if s.len() < 2048 {
                                    true
                                } else {
                                    serde_json::to_string(&v)
                                        .map(|t| t.len())
                                        .unwrap_or(usize::MAX)
                                        < 256
                                };
                                if short {
                                    details.entry(k).or_insert(v);
                                }
                            }
                        }
                    }

                    CheckResult {
                        name: method_name.to_string(),
                        status: CheckStatus::Pass,
                        timestamp,
                        duration_ms: Some(duration_ms),
                        http_status: Some(info.status),
                        endpoint: endpoint.clone(),
                        details: if details.is_empty() { None } else { Some(details) },
                        error: None,
                        error_message: None,
                        evidence: Some(format!(
                            "Sent JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and no params.",
                        )),
                    }
                }
                Err(e) => fail_result(
                    method_name,
                    &endpoint,
                    timestamp,
                    &e,
                    format!("Send a JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and empty params."),
                ),
            }
        })
    }
}
