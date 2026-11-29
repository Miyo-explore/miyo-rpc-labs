//! Shared helpers for the diagnostic checks: result-field parsing,
//! failure-result construction, and arbitrary-probe result shaping.

use super::types::{CheckResult, CheckStatus, IssueCategory};
use crate::error::MiyoError;
use serde_json::Value;

/// Parse a u64 out of a result field that Stellar RPC serializes as a JSON
/// string in some responses and as a number in others; accept both, and
/// reject anything else (missing field, wrong type, unparseable string).
pub(crate) fn parse_u64_field(result: &Value, field: &str) -> Option<u64> {
    match result.get(field) {
        Some(Value::String(s)) => s.parse::<u64>().ok(),
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    }
}

/// Parse a ledger sequence out of a `getLatestLedger` result.
///
/// Stellar RPC serializes the sequence as a JSON string in some responses
/// and as a number in others; accept both, and reject anything else
/// (missing field, wrong type, unparseable string).
pub(crate) fn parse_ledger_sequence(result: &Value) -> Option<u64> {
    parse_u64_field(result, "sequence")
}

/// Build a failure result from an error.
pub(crate) fn fail_result(
    name: &str,
    endpoint: &str,
    timestamp: String,
    err: &MiyoError,
    evidence: String,
) -> CheckResult {
    let message = err.to_string();
    let category = IssueCategory::from_error(err);

    // Every failure carries its provider error shape in `details`
    // (see `classify_error_shape`): the coarse `IssueCategory` says
    // *what kind* of failure it is, the shape says *how* the provider
    // failed. For a rate-limited response, the server-supplied
    // `Retry-After` is also surfaced verbatim plus its numeric seconds
    // form when it parses as an integer. Nothing is synthesised when
    // the header is absent or non-numeric.
    let mut details = serde_json::Map::new();
    details.insert(
        "error_shape".to_string(),
        Value::String(crate::error::classify_error_shape(err).to_string()),
    );
    if let MiyoError::HttpError {
        status: 429,
        retry_after: Some(raw),
        ..
    } = err
    {
        details.insert("retry_after".to_string(), Value::String(raw.clone()));
        if let Ok(secs) = raw.trim().parse::<u64>() {
            details.insert("retry_after_secs".to_string(), Value::from(secs));
        }
    }

    CheckResult {
        name: name.to_string(),
        status: CheckStatus::Fail,
        timestamp,
        duration_ms: None,
        http_status: None,
        endpoint: endpoint.to_string(),
        details: Some(details),
        error: Some(category),
        error_message: Some(message),
        evidence: Some(evidence),
    }
}

/// Describe params for the evidence line without ever echoing raw values.
pub(crate) fn describe_params(params: &Option<Value>) -> &'static str {
    match params {
        None | Some(Value::Null) => "no params",
        Some(_) => "params (values redacted)",
    }
}

/// Insert a JSON-RPC `result` into `details`, representing object and
/// non-object shapes consistently and flagging truncation explicitly.
pub(crate) fn insert_result(details: &mut serde_json::Map<String, Value>, result: &Value) {
    let serialized = serde_json::to_string(result).unwrap_or_default();
    if serialized.len() < 2048 {
        match result {
            Value::Object(map) => {
                for (k, v) in map {
                    details.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            other => {
                details.insert("result".to_string(), other.clone());
            }
        }
    } else {
        details.insert("result_truncated".to_string(), Value::Bool(true));
        details.insert(
            "result_size_bytes".to_string(),
            Value::Number(serde_json::Number::from(serialized.len())),
        );
    }
}
