//! [`SimpleMethodCheck`]: a no-parameter built-in method check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{fail_result, parse_u64_field};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// What counts as a valid `result` for a no-parameter method check.
///
/// Each built-in method defines its own answer shape, so validation is
/// per-method, not generic: a result that proves nothing (empty object,
/// wrong type, unhealthy status) must fail the check instead of passing
/// on the strength of a 200 response alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultValidation {
    /// Any well-formed result passes; no field is required.
    Any,
    /// `result` must be an object with `field` present as a string.
    StringField(&'static str),
    /// `result` must be an object with `field` present as a non-empty string.
    NonEmptyStringField(&'static str),
    /// `result` must be an object with `field` present as a JSON number,
    /// or as a string that parses as an unsigned integer. Stellar RPC
    /// serializes numbers both ways; live endpoints return a number.
    NumericField(&'static str),
    /// `result` must be an object with `field` present as a string equal
    /// to `expected`.
    StringEquals {
        field: &'static str,
        expected: &'static str,
    },
}

impl ResultValidation {
    /// Check `result` against this requirement, returning the failure
    /// reason or `None` when the result satisfies it. A non-object
    /// result has no fields, so every field requirement fails on it.
    /// The reason never echoes provider-controlled values: it names the
    /// method, the field, and the expectation only.
    fn check(&self, method_name: &str, result: &Value) -> Option<String> {
        match self {
            ResultValidation::Any => None,
            ResultValidation::StringField(field) => match result.get(field) {
                Some(Value::String(_)) => None,
                _ => Some(format!(
                    "{method_name} result has no usable '{field}' field"
                )),
            },
            ResultValidation::NonEmptyStringField(field) => match result.get(field) {
                Some(Value::String(s)) if !s.is_empty() => None,
                Some(Value::String(_)) => {
                    Some(format!("{method_name} result has an empty '{field}' field"))
                }
                _ => Some(format!(
                    "{method_name} result has no usable '{field}' field"
                )),
            },
            ResultValidation::NumericField(field) => {
                if parse_u64_field(result, field).is_some() {
                    None
                } else {
                    Some(format!(
                        "{method_name} result has no usable '{field}' field"
                    ))
                }
            }
            ResultValidation::StringEquals { field, expected } => match result.get(field) {
                Some(Value::String(s)) if s == *expected => None,
                Some(Value::String(_)) => Some(format!(
                    "{method_name} result '{field}' is not {expected:?}"
                )),
                _ => Some(format!(
                    "{method_name} result has no usable '{field}' field"
                )),
            },
        }
    }
}

/// A concrete check implementation for a Stellar RPC method that takes no params.
#[derive(Debug, Clone)]
pub struct SimpleMethodCheck {
    pub method_name: &'static str,
    pub description: &'static str,
    /// Field name in the result to extract as the "primary value" (optional).
    pub primary_field: Option<&'static str>,
    /// What the result must contain for the check to pass. Unlike
    /// [`Self::primary_field`], which is only surfaced in `details` when
    /// present, a result that fails validation is a `Fail`
    /// (`missing_field` shape): a method that answers without its
    /// defining field — or with an unhealthy value — has not proven
    /// anything.
    pub result_validation: ResultValidation,
}

impl RpcCheck for SimpleMethodCheck {
    fn name(&self) -> &str {
        self.method_name
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        let method_name = self.method_name;
        let description = self.description;
        let primary_field = self.primary_field;
        let result_validation = self.result_validation;
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();

            // The latest ledger and the network identity are shared
            // with the derived checks: resolve them once per run
            // through the context instead of asking the endpoint again
            // for each consumer. The other no-parameter methods keep
            // their own direct call — their results are not shared.
            let call_result: Result<(u64, u16, Value), MiyoError> = match method_name {
                "getLatestLedger" => ctx
                    .latest_ledger(client)
                    .await
                    .map(|shared| (shared.duration_ms, shared.http_status, shared.result)),
                "getNetwork" => ctx
                    .network(client)
                    .await
                    .map(|shared| (shared.duration_ms, shared.http_status, shared.result)),
                _ => client
                    .call::<Value>(method_name, None)
                    .await
                    .map(|(info, result)| (info.duration.as_millis() as u64, info.status, result)),
            };

            match call_result {
                Ok((duration_ms, http_status, result)) => {
                    // A result that fails its method's validation fails
                    // the check: the method answered, but without the
                    // field — or value — its result is defined by.
                    if let Some(reason) = result_validation.check(method_name, &result) {
                        return fail_result(
                            method_name,
                            &endpoint,
                            timestamp,
                            &MiyoError::MissingField(reason),
                            format!(
                                "Sent JSON-RPC 2.0 POST to {endpoint} with method '{method_name}' and no params."
                            ),
                        );
                    }
                    let mut details = serde_json::Map::new();
                    details.insert("description".to_string(), Value::String(description.to_string()));
                    details.insert("http_status".to_string(), Value::Number(serde_json::Number::from(http_status)));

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
                        http_status: Some(http_status),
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
